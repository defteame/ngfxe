// SPDX-License-Identifier: MPL-2.0

//! A build with USB and Bluetooth takes its links in the order of its routes, nobody asked (`ngfxe_app_model::content::flow`):
//! the next is tried only where the one before never came up. Once the phone answered, asked its person or took a part, the
//! item stops, and sent again it goes by the same link: the 7610, its files over the cable, and into its Inbox over
//! Bluetooth.
//!
//! Of links that are turned on in the phone, the 6600's infrared and Bluetooth, an item goes by the first that is on, and
//! asks for one where none is.
//!
//! A build with the FBUS cable leaves the link to its person. A file they send by Bluetooth waits until the phone has it
//! on.

use std::time::Duration;

use ngfxe_app_model::content::cable::{LINKS, PcIdent, Seen};
use ngfxe_app_model::content::flow::{Flow, FlowOptions, PcPort};
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::{ContentFile, ItemView, QueueCmd, RefusedWhy, Stage, Via};
use ngfxe_app_model::files::FolderHeld;
use ngfxe_content::fixture as synth;
use ngfxe_desc::Ev;
use ngfxe_desc::content::{ContentCaps, ContentKind, InstallRecipe, Route, Transport as Link, TransportCaps, UserStep};
use ngfxe_pc::error::{Error, Trouble};
use ngfxe_pc::files::{Drive, FileAnswer, FileStep};
use ngfxe_pc::io::Ask;
use ngfxe_pc::job::{JobError, Outcome};
use ngfxe_pc::{Job, JobId, Transport, Update};

const USB: Transport = Transport::Usb;
const AIR: Transport = Transport::Bluetooth;
const IR: Transport = Transport::Irda;

fn caps(product: &str, version: &str) -> &'static ContentCaps {
    ngfxe_catalogue::content_caps(product, version).expect("a build of the catalogue")
}

fn build() -> &'static ContentCaps {
    caps("RH-51", "4.0421.4")
}

/// The 6600, both of whose links go into its Inbox.
fn inbox_build() -> &'static ContentCaps {
    caps("NHL-10", "5.53.0")
}

/// The PC: the jobs it was given, by their links. `no_usb`: it can't take one over USB at all. `off`: the links that are
/// off in the phone.
#[derive(Default)]
struct Pc {
    jobs: Vec<Job>,
    no_usb: bool,
    off: Vec<Transport>,
}

impl PcPort for Pc {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        if self.no_usb && job.transport() == USB {
            return Err(String::from("the phone has no USB"));
        }
        self.jobs.push(job);
        Ok(JobId(u32::try_from(self.jobs.len()).unwrap()))
    }

    fn stop(&mut self, _: Transport, _: JobId) {}

    fn live(&self, link: Transport) -> bool {
        !self.off.contains(&link)
    }
}

struct Bench {
    flow: Flow,
    pc: Pc,
    item: u32,
}

impl Bench {
    /// A picture queued, and its first job given.
    fn new(pc: Pc) -> Bench {
        Bench::of(build(), &[Link::Usb, Link::Bluetooth], pc)
    }

    /// The same for the 6600, these of its links `off` in it.
    fn inbox(off: &[Transport]) -> Bench {
        let pc = Pc {
            off: off.to_vec(),
            ..Pc::default()
        };
        Bench::of(inbox_build(), &[Link::Irda, Link::Bluetooth], pc)
    }

    fn of(build: &'static ContentCaps, links: &[Link], pc: Pc) -> Bench {
        let opts = FlowOptions {
            links: links.to_vec(),
            ..FlowOptions::default()
        };
        let mut flow = Flow::with(Some(build), opts);
        let file = ContentFile::new("Lake.gif", synth::gif()).dated(Some(1_095_768_000_000));
        let item = flow.add(vec![file])[0];
        let mut b = Bench { flow, pc, item };
        b.pump();
        b
    }

    fn pump(&mut self) {
        self.pump_at(1);
    }

    /// The same at so many seconds of the phone's time.
    fn pump_at(&mut self, secs: u64) {
        // a link may get its item from one after it in the queue's order of links
        for _ in 0..2 {
            self.flow.pump(&mut self.pc, Duration::from_secs(secs));
        }
    }

    /// The links of the jobs given.
    fn by(&self) -> Vec<Transport> {
        self.pc.jobs.iter().map(Job::transport).collect()
    }

    fn id(&self) -> JobId {
        JobId(u32::try_from(self.pc.jobs.len()).unwrap())
    }

    /// The last job ends with `result`.
    fn end(&mut self, result: Result<Outcome, JobError>) {
        let link = self.pc.jobs.last().expect("a job").transport();
        self.flow.update(link, &Update::Finished { id: self.id(), result });
        self.pump();
    }

    fn fails(&mut self, e: Error) {
        self.end(Err(JobError::Link(e)));
    }

    fn view(&self) -> ItemView {
        self.flow.view().items[0].clone()
    }

    fn why(&self) -> Option<RefusedWhy> {
        match self.view().stage {
            Stage::Refused { why, .. } => Some(why),
            _ => None,
        }
    }
}

fn silent() -> Error {
    Error::Timeout(String::from("nothing on the cable"))
}

fn drives() -> Result<Outcome, JobError> {
    let own = Drive {
        path: String::from("C:"),
        ..Drive::default()
    };
    Ok(Outcome::Files(vec![FileAnswer::Drives(vec![own])]))
}

/// The one route the item's view has, as the page shows it.
fn way(i: &ItemView) -> (Via, &str) {
    assert_eq!((i.routes.len(), i.route), (1, Some(0)), "{:?}", i.routes);
    (i.routes[0].via, &i.routes[0].words)
}

#[test]
fn the_first_link_is_usb_and_nobody_is_asked() {
    let mut b = Bench::new(Pc::default());
    assert_eq!(b.by(), [USB]);
    assert_eq!(way(&b.view()), (Via::Usb, "Gallery › Images, over the USB cable"));
    // a way kept from before, or asked for, changes nothing
    b.flow.command(QueueCmd::Prefer {
        via: Some(Via::Bluetooth),
    });
    let _ = b.flow.add(vec![ContentFile::new("Hill.gif", synth::gif())]);
    b.flow.command(QueueCmd::Route { item: 2, route: 1 });
    assert_eq!(way(&b.flow.view().items[1]).0, Via::Usb);
}

#[test]
fn the_next_is_taken_where_the_first_never_came_up() {
    let mut b = Bench::new(Pc::default());
    b.fails(silent());
    assert_eq!(b.by(), [USB, AIR], "once each");
    assert_eq!(b.view().stage, Stage::Connecting);
    assert_eq!(way(&b.view()), (Via::Bluetooth, "Messaging › Inbox, over Bluetooth"));

    // the PC has no way to it at all
    let b = Bench::new(Pc {
        no_usb: true,
        ..Pc::default()
    });
    assert_eq!(b.by(), [AIR]);
}

#[test]
fn an_item_the_phone_answered_goes_no_other_way() {
    // the phone showed its drives, and then went silent
    let mut b = Bench::new(Pc::default());
    b.end(drives());
    b.fails(silent());
    assert_eq!(b.by(), [USB, USB]);
    assert!(b.why().is_some(), "{:?}", b.view().stage);

    // it went silent, or away, with the file on its way: a part of it may be there
    for e in [silent(), Error::Closed] {
        let mut b = Bench::new(Pc::default());
        b.end(drives());
        b.end(Ok(Outcome::Files(vec![FileAnswer::Entries(Vec::new())])));
        let Some(Job::Files { steps, .. }) = b.pc.jobs.last() else {
            panic!("{:?}", b.pc.jobs.last())
        };
        assert!(
            matches!(&steps[0], FileStep::Write { modified: Some(t), .. } if t == "20040921T120000Z"),
            "the file is on its way, with its date"
        );
        b.fails(e);
        assert_eq!(b.by(), [USB; 3]);
        assert!(b.why().is_some(), "{:?}", b.view().stage);
    }

    // it refused the session, or its link came up and ended
    for e in [
        Error::Refused {
            what: String::from("CONNECT"),
            code: 0xC3,
        },
        Error::Closed,
    ] {
        let mut b = Bench::new(Pc::default());
        b.fails(e);
        assert_eq!(b.by(), [USB]);
        assert!(b.why().is_some(), "{:?}", b.view().stage);
    }
}

#[test]
fn sent_again_it_goes_the_way_the_phone_knows_it_by() {
    // over Bluetooth the phone asked its person, and nobody answered
    let mut b = Bench::new(Pc::default());
    b.fails(silent());
    let id = b.id();
    b.flow.update(
        AIR,
        &Update::Asks {
            id,
            what: Some(Ask::Accept),
        },
    );
    b.fails(Error::Bluetooth(Trouble::NotAccepted));
    assert_eq!(b.why(), Some(RefusedWhy::Declined));
    b.flow.command(QueueCmd::Retry { item: b.item });
    b.pump();
    assert_eq!(b.by(), [USB, AIR, AIR]);

    // no link came up: the last says so, and sent again it begins with the first
    let mut b = Bench::new(Pc::default());
    b.fails(silent());
    b.fails(Error::Bluetooth(Trouble::NotFound));
    assert_eq!(b.by(), [USB, AIR]);
    assert_eq!(b.why(), Some(RefusedWhy::NoAnswer));
    b.flow.command(QueueCmd::Retry { item: b.item });
    b.pump();
    assert_eq!(b.by(), [USB, AIR, USB]);
}

/// The cable needs nothing of its person: where it never came up, nobody is asked for Bluetooth in its place. What goes over
/// Bluetooth alone asks for it.
#[test]
fn bluetooth_is_asked_for_only_by_what_has_no_other_way() {
    let mut b = Bench::new(Pc {
        off: vec![AIR],
        ..Pc::default()
    });
    b.fails(silent());
    assert_eq!(b.by(), [USB]);
    assert_eq!(b.why(), Some(RefusedWhy::NoAnswer));
    assert!(!b.flow.busy());

    let card = synth::vcard("Iris", "Tester", "+15550099");
    b.flow.add(vec![ContentFile::new("Iris.vcf", card)]);
    b.pump();
    assert_eq!(b.by(), [USB]);
    assert_eq!(step(&b.flow.view().items[1]), Some(turns_on(build(), Link::Bluetooth)));
    b.pc.off.clear();
    b.pump();
    assert_eq!(b.by(), [USB, AIR]);
    assert_eq!(
        way(&b.flow.view().items[1]),
        (Via::Bluetooth, "Contacts, over Bluetooth")
    );
}

/// A phone at its first start asks for the time and the date, and takes notice of no cable until it has them.
#[test]
fn a_phone_that_takes_no_notice_of_the_cable_may_be_asking_something_first() {
    let mut b = Bench::new(Pc {
        off: vec![AIR],
        ..Pc::default()
    });
    b.flow.unnoticed();
    assert_eq!(b.view().stage, Stage::Unnoticed);
    // it waits, and the phone is looked for again
    for n in 2..5 {
        b.fails(silent());
        let id = b.id();
        let started = Update::Started {
            id,
            what: String::new(),
        };
        b.flow.update(USB, &started);
        assert_eq!((b.by(), b.view().stage), (vec![USB; n], Stage::Unnoticed));
        assert!(b.flow.waits_for_answers());
    }

    // answered: the file goes, and what stops it then is another matter
    b.end(drives());
    assert!(!b.flow.waits_for_answers());
    let id = b.id();
    b.flow.update(
        USB,
        &Update::Started {
            id,
            what: String::new(),
        },
    );
    assert_eq!(b.view().stage, Stage::Connecting);
    b.flow.unnoticed();
    assert_eq!(b.view().stage, Stage::Connecting, "the phone answered");
    b.fails(silent());
    assert_eq!(b.why(), Some(RefusedWhy::NoAnswer));

    // cancelled meanwhile, it only says that
    b.flow.command(QueueCmd::Retry { item: b.item });
    b.pump();
    b.flow.command(QueueCmd::Cancel { item: b.item });
    b.flow.unnoticed();
    assert_eq!(b.view().stage, Stage::Cancelling);

    // cancelled while it is looked for again, nothing goes any more
    let mut b = Bench::new(Pc {
        off: vec![AIR],
        ..Pc::default()
    });
    b.flow.unnoticed();
    b.fails(silent());
    b.flow.command(QueueCmd::Cancel { item: b.item });
    b.pump();
    b.end(Err(JobError::Stopped(String::from("stopped by the person"))));
    assert!(
        matches!(b.view().stage, Stage::Cancelled { .. }),
        "{:?}",
        b.view().stage
    );
    b.pump_at(100);
    assert_eq!((b.by(), b.flow.busy()), (vec![USB; 2], false));

    // a phone that has Bluetooth on gets it by that, and is asked nothing
    let mut b = Bench::new(Pc::default());
    b.flow.unnoticed();
    b.fails(silent());
    assert_eq!((b.by(), b.view().stage), (vec![USB, AIR], Stage::Connecting));

    // over the air nobody looks at the cable
    let mut b = Bench::inbox(&[]);
    b.flow.unnoticed();
    assert_eq!(b.view().stage, Stage::Connecting);
}

/// Into the folders of the phone's own drive that are a person's, and into no other of it, whatever was asked for.
#[test]
fn a_file_goes_into_a_person_s_folder_alone() {
    for (path, card, taken) in [
        (vec!["Nokia", "Images", "Trip"], false, true),
        (vec!["Nokia"], false, true),
        (vec!["System", "Apps"], false, false),
        (vec![], false, false),
        (vec!["Nokia", "..", "System"], false, false),
        (vec!["System", "Apps"], true, true),
    ] {
        let into = FolderHeld {
            id: None,
            words: path.join(" › "),
            path: path.iter().map(|p| (*p).to_owned()).collect(),
            card,
        };
        let mut flow = Flow::with(
            Some(build()),
            FlowOptions {
                links: vec![Link::Usb],
                ..FlowOptions::default()
            },
        );
        flow.add_into(vec![ContentFile::new("Lake.gif", synth::gif())], Some(&into));
        let i = &flow.view().items[0];
        assert_eq!(i.stage == Stage::Checked, taken, "{path:?}: {:?}", i.stage);
        let mut pc = Pc::default();
        flow.pump(&mut pc, Duration::ZERO);
        assert_eq!(pc.jobs.len(), usize::from(taken), "{path:?}");
    }
}

#[test]
fn a_cancelled_item_goes_nowhere() {
    let mut b = Bench::new(Pc::default());
    b.flow.command(QueueCmd::Cancel { item: b.item });
    b.pump();
    b.fails(silent());
    assert_eq!(b.by(), [USB]);
    assert!(
        matches!(b.view().stage, Stage::Cancelled { .. }),
        "{:?}",
        b.view().stage
    );
}

/// Nobody answers the search over infrared.
fn nobody() -> Result<Outcome, JobError> {
    Err(JobError::Irda(Error::NotFound(String::from("no device answered"))))
}

/// The step an item asks for.
fn step(i: &ItemView) -> Option<&str> {
    match &i.stage {
        Stage::WaitingLink { words, step: true } => Some(words),
        _ => None,
    }
}

/// What turns `link` on in the build's phone, in its own words.
fn turns_on(caps: &ContentCaps, link: Link) -> &'static str {
    let way = caps.transports.iter().find(|t| t.transport == link);
    way.expect("a link of the phone").before[0].text
}

#[test]
fn the_link_that_is_on_in_the_phone_takes_the_file() {
    for (off, by, via, words) in [
        (&[AIR][..], IR, Via::Infrared, "Messaging › Inbox, over infrared"),
        (&[IR][..], AIR, Via::Bluetooth, "Messaging › Inbox, over Bluetooth"),
        // both are on: infrared
        (&[][..], IR, Via::Infrared, "Messaging › Inbox, over infrared"),
    ] {
        let b = Bench::inbox(off);
        assert_eq!(b.by(), [by], "{off:?} off");
        assert_eq!(way(&b.view()), (via, words));
        assert_eq!(b.view().stage, Stage::Connecting, "nothing is asked");
    }
}

#[test]
fn with_none_on_it_asks_for_infrared_and_goes_by_what_comes_on() {
    for (on, then) in [(IR, &[AIR][..]), (AIR, &[IR][..])] {
        let mut b = Bench::inbox(&[IR, AIR]);
        assert_eq!(b.by(), []);
        assert_eq!(step(&b.view()), Some(turns_on(inbox_build(), Link::Irda)));
        assert!(b.flow.busy(), "it waits for its person");
        b.flow.take_lines();
        b.pump();
        assert_eq!(b.flow.take_lines(), <[String; 0]>::default(), "said once");
        b.pc.off = then.to_vec();
        b.pump();
        assert_eq!(b.by(), [on]);
        assert_eq!(b.view().stage, Stage::Connecting);
    }

    // cancelled meanwhile
    let mut b = Bench::inbox(&[IR, AIR]);
    b.flow.command(QueueCmd::Cancel { item: b.item });
    b.pc.off.clear();
    b.pump();
    assert_eq!(b.by(), []);
    assert!(!b.flow.busy());
}

#[test]
fn infrared_that_went_off_again_is_asked_for_again() {
    let mut b = Bench::inbox(&[AIR]);
    b.pc.off.push(IR);
    b.end(nobody());
    assert_eq!(b.by(), [IR]);
    assert_eq!(step(&b.view()), Some(turns_on(inbox_build(), Link::Irda)));
    b.pc.off = vec![AIR];
    b.pump();
    assert_eq!(b.by(), [IR, IR]);

    // on, and nobody answered over it: Bluetooth where that is on, or once it is
    let mut b = Bench::inbox(&[]);
    b.end(nobody());
    assert_eq!(b.by(), [IR, AIR]);
    let mut b = Bench::inbox(&[AIR]);
    b.end(nobody());
    assert_eq!(b.by(), [IR]);
    assert_eq!(step(&b.view()), Some(turns_on(inbox_build(), Link::Bluetooth)));

    // both on, and nobody answered over either
    let mut b = Bench::inbox(&[]);
    b.end(nobody());
    b.fails(Error::Bluetooth(Trouble::NotFound));
    b.pump();
    assert_eq!(b.by(), [IR, AIR]);
    assert_eq!(b.why(), Some(RefusedWhy::NoAnswer));
    assert!(!b.flow.busy());
}

#[test]
fn a_link_the_phone_answered_on_is_asked_for_alone() {
    // over infrared the phone went silent with the file on its way
    let mut b = Bench::inbox(&[AIR]);
    let id = b.id();
    let progress = Update::Progress {
        id,
        done: 10,
        total: 1_000,
    };
    b.flow.update(IR, &progress);
    b.end(Err(JobError::Irda(Error::Timeout(String::from("the link went quiet")))));
    assert_eq!(b.by(), [IR]);
    assert!(b.why().is_some(), "{:?}", b.view().stage);
    // infrared went off and Bluetooth came on: sent again, it still goes by infrared
    b.pc.off = vec![IR];
    b.flow.command(QueueCmd::Retry { item: b.item });
    b.pump();
    assert_eq!(b.by(), [IR]);
    assert_eq!(step(&b.view()), Some(turns_on(inbox_build(), Link::Irda)));
    b.pc.off.clear();
    b.pump();
    assert_eq!(b.by(), [IR, IR]);
    // on, and nobody answered this time
    b.end(nobody());
    b.pump();
    assert_eq!(b.by(), [IR, IR]);
    assert_eq!(b.why(), Some(RefusedWhy::NoAnswer));
}

/// A phone with the FBUS cable and infrared, and Bluetooth into its Inbox too.
fn with_cable() -> &'static ContentCaps {
    const EV: Ev = Ev::d("made for this test");
    const ON: &[UserStep] = &[UserStep {
        text: "Turn on Bluetooth: Menu › Bluetooth",
        ev: EV,
    }];
    let c = caps("RH-20", "04.08");
    let mut links = c.transports.to_vec();
    links.push(TransportCaps {
        transport: Link::Bluetooth,
        before: ON,
        ev: EV,
    });
    let mut routes = c.routes.to_vec();
    routes.push(Route {
        kind: ContentKind::Gif,
        transport: Link::Bluetooth,
        recipe: InstallRecipe::ObexInbox { mime: "image/gif" },
        lands: "Messages › Inbox",
        after: &[],
        ev: EV,
    });
    Box::leak(Box::new(ContentCaps {
        transports: links.leak(),
        routes: routes.leak(),
        ..*c
    }))
}

/// Files their person sends by `via` to the phone of [`with_cable`], its Bluetooth off.
fn sent_by(via: Via, names: &[&str]) -> Bench {
    let mut flow = Flow::with(Some(with_cable()), FlowOptions::default());
    flow.command(QueueCmd::Prefer { via: Some(via) });
    let files = names.iter().map(|n| ContentFile::new(n, synth::gif())).collect();
    let item = flow.add(files)[0];
    let pc = Pc {
        off: vec![AIR],
        ..Pc::default()
    };
    let mut b = Bench { flow, pc, item };
    b.pump();
    b
}

#[test]
fn a_file_sent_by_bluetooth_waits_until_the_phone_has_it_on() {
    let on = turns_on(with_cable(), Link::Bluetooth);
    let mut b = sent_by(Via::Bluetooth, &["Lake.gif"]);
    let i = b.view();
    assert!(i.routes.len() > 1, "its person may choose another");
    assert_eq!(i.routes[i.route.unwrap()].via, Via::Bluetooth);
    // however long, and the phone is looked for by nobody
    for s in [2, 70, 4_000] {
        b.flow.pump(&mut b.pc, Duration::from_secs(s));
        assert_eq!((step(&b.view()), b.by()), (Some(on), vec![]));
    }
    assert!(b.flow.busy(), "the machine goes on saying what is on");
    b.pc.off.clear();
    b.pump();
    assert_eq!((b.by(), b.view().stage), (vec![AIR], Stage::Connecting));
    let started = Update::Started {
        id: b.id(),
        what: String::new(),
    };
    b.flow.update(AIR, &started);
    assert_eq!(b.view().stage, Stage::Connecting, "it is on: nothing is asked");

    // nobody answered, and by then it is off: sent again, the item waits again
    b.pc.off.push(AIR);
    b.fails(Error::Bluetooth(Trouble::NotFound));
    assert_eq!(b.why(), Some(RefusedWhy::NoAnswer));
    b.flow.command(QueueCmd::Retry { item: b.item });
    b.pump();
    assert_eq!((step(&b.view()), b.by().len()), (Some(on), 1));
}

#[test]
fn a_file_that_waits_for_bluetooth_goes_by_the_cable_or_not_at_all_once_its_person_says_so() {
    let mut b = sent_by(Via::Bluetooth, &["Lake.gif", "Hill.gif"]);
    let cable = b.view().routes.iter().position(|r| r.via == Via::Cable).unwrap();
    b.flow.command(QueueCmd::Route {
        item: b.item,
        route: u32::try_from(cable).unwrap(),
    });
    b.pump();
    assert_eq!(b.by(), [Transport::Fbus]);
    b.flow.command(QueueCmd::Cancel { item: 2 });
    b.pc.off.clear();
    b.pump();
    assert!(matches!(b.flow.view().items[1].stage, Stage::Cancelled { .. }));
    assert_eq!(b.by(), [Transport::Fbus]);

    // infrared is looked for as it always was: its job goes out at once
    let mut b = sent_by(Via::Infrared, &["Lake.gif"]);
    b.pc.off.push(IR);
    b.pump();
    assert_eq!(b.by(), [IR]);
    assert_eq!(step(&b.view()), Some(turns_on(with_cable(), Link::Irda)));
}

/// The page is told which links are on in the phone though nothing is queued, and again once one goes off.
#[test]
fn the_page_knows_which_links_are_on_in_the_phone() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("NHL-10"),
        version: String::from("5.53.0"),
        links: [true, true, true, false],
        memory: false,
    });
    // what the page is told after each slice, of the links alone
    let mut told = |on: &[usize]| {
        let seen: [Seen; LINKS] = std::array::from_fn(|k| Seen {
            live: on.contains(&k),
            ..Seen::default()
        });
        let _ = m.exchange(Duration::from_millis(1), 1, &seen, true);
        m.view_changed().map(|v| v.on)
    };
    // nobody turns the cable on
    assert_eq!(told(&[0]), None);
    assert_eq!(told(&[0, 2]), Some(vec![Via::Bluetooth]));
    assert_eq!(told(&[0, 2]), None);
    assert_eq!(told(&[0, 1, 2]), Some(vec![Via::Infrared, Via::Bluetooth]));
    assert_eq!(told(&[0]), Some(Vec::new()));
}

/// What the machine says of each link once a slice reaches the queue.
#[test]
fn the_pc_module_takes_the_link_that_is_on() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("NHL-10"),
        version: String::from("5.53.0"),
        links: [true, true, true, false],
        memory: false,
    });
    let _ = m.add(vec![ContentFile::new("Lake.gif", synth::gif())]);
    let slice = |m: &mut PcModule, k: u64, on: &[usize]| {
        let seen: [Seen; LINKS] = std::array::from_fn(|k| Seen {
            live: on.contains(&k),
            ..Seen::default()
        });
        m.exchange(Duration::from_millis(k), k, &seen, true).want
    };
    // the cable alone, which takes no file on this phone
    assert_eq!(slice(&mut m, 1, &[0]), [false; LINKS]);
    assert_eq!(step(&m.view().items[0]), Some(turns_on(inbox_build(), Link::Irda)));
    assert!(m.busy(), "the machine goes on saying what is on");
    assert_eq!(slice(&mut m, 2, &[0, 2]), [false, false, true, false]);
    assert_eq!(m.view().items[0].stage, Stage::Connecting);
}

/// The cable goes in, and out and in again after three seconds of the phone's: nothing to speak of, as a cable that was in
/// while the phone started needs it. The second time the item says what the person may have to do first, and from then on
/// the cable stays in. A phone that never gets its answers is not looked for for ever.
#[test]
fn the_second_time_in_vain_the_row_says_what_to_do_on_the_phone() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-51"),
        version: String::from("4.0421.4"),
        links: [true, false, true, true],
        memory: false,
    });
    let _ = m.add(vec![ContentFile::new("Lake.gif", synth::gif())]);
    let mut slice = |tenths: u64| {
        let seen: [Seen; LINKS] = std::array::from_fn(|k| Seen {
            live: k == 3,
            held: k == 3,
            ..Seen::default()
        });
        let x = m.exchange(Duration::from_millis(100 * tenths), tenths, &seen, true);
        (x.cable_again, m.view().items[0].stage.clone())
    };
    let (mut turns, mut said, mut end) = (Vec::new(), None, None);
    for t in 1..10_000 {
        let (again, stage) = slice(t);
        if again {
            turns.push(t);
        }
        if stage == Stage::Unnoticed {
            said = said.or(Some(t));
        } else if stage != Stage::Connecting {
            end = Some((t, stage));
            break;
        }
    }
    assert_eq!(turns, [turns[0], turns[0] + 30]);
    assert_eq!(said, Some(turns[1]));
    let Some((t, Stage::Refused { why, .. })) = end else {
        panic!("{end:?}")
    };
    assert_eq!(why, RefusedWhy::Unnoticed);
    // eleven jobs of a minute each
    assert!((6_600..6_700).contains(&t), "{t}");
}
