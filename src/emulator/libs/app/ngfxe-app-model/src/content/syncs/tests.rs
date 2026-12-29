// SPDX-License-Identifier: MPL-2.0

use ngfxe_pc::sync::Standing;
use ngfxe_syncml::Stage;

use super::*;

const CARD: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Iris\r\nEND:VCARD\r\n";
const JOB: JobId = JobId(1);

/// The computer: the jobs it was given. `none`: it has no such link.
#[derive(Default)]
struct Port {
    jobs: Vec<Job>,
    none: bool,
}

impl PcPort for Port {
    fn run(&mut self, job: Job) -> Result<JobId, String> {
        if self.none {
            return Err(String::from("no link"));
        }
        self.jobs.push(job);
        Ok(JobId(u32::try_from(self.jobs.len()).unwrap()))
    }

    fn stop(&mut self, _: Transport, _: JobId) {}

    fn live(&self, _: Transport) -> bool {
        true
    }
}

fn service() -> Service {
    let mut s = Service::default();
    s.put(&[("text/x-vcard", CARD)]).expect("a card");
    s.stores[0].anchor = String::from("20261225T120000Z");
    s
}

fn view(stage: PcSyncStage, why: Option<&str>) -> Option<PcSync> {
    Some(PcSync {
        stage,
        why: why.map(str::to_owned),
        air: false,
        over: None,
    })
}

/// One asked for and begun over USB: the phone at it.
fn under_way() -> (Syncs, Port) {
    let (mut s, mut port) = (
        Syncs::default().over(Transport::Usb, true, Names::default()),
        Port::default(),
    );
    s.ask(false, false, None);
    assert!(s.turn(true).asks);
    s.lent(&service().octets());
    assert_eq!(s.pump(&mut port), Some((Transport::Usb, JOB)));
    let started = Update::Started {
        id: JOB,
        what: String::new(),
    };
    s.update(Transport::Usb, &started);
    assert_eq!(s.view_changed(), view(PcSyncStage::Running, None));
    (s, port)
}

fn ends(s: &mut Syncs, result: Result<Outcome, JobError>) {
    s.update(Transport::Usb, &Update::Finished { id: JOB, result });
}

#[test]
fn the_service_is_borrowed_and_given_back() {
    let (mut s, mut port) = (
        Syncs::default().over(Transport::Usb, false, Names::default()),
        Port::default(),
    );
    assert_eq!((s.busy(), s.view_changed()), (false, None));
    s.ask(false, false, None);
    assert!(s.busy() && s.take_begun() && !s.take_begun());
    assert_eq!(s.view_changed(), view(PcSyncStage::Waiting, None));
    // an install has the link: the copy is taken after it
    assert_eq!(s.turn(false), SyncTurn::default());
    assert_eq!(s.pump(&mut port), None);
    let asked = s.turn(true);
    assert_eq!((asked.asks, asked.out), (true, false));
    s.lent(&service().octets());
    assert_eq!((s.turn(true).asks, s.turn(true).out), (false, true));
    assert_eq!(s.pump(&mut port), Some((Transport::Usb, JOB)));
    let Some(Job::Sync {
        service: given,
        stores,
        names,
        ..
    }) = port.jobs.pop()
    else {
        panic!("a synchronisation");
    };
    assert_eq!(*given, service());
    assert_eq!(stores, ["contacts", "calendar"]);
    assert_eq!(*names, Names::default());
    // a second request changes nothing
    s.ask(false, false, None);
    assert_eq!(s.pump(&mut port), None);

    let mut after = service();
    after.put(&[("text/x-vcard", CARD)]).expect("a card");
    let done = Synced::Done(Box::new(after.clone()));
    ends(&mut s, Ok(Outcome::Synced(done)));
    assert_eq!(s.view_changed(), view(PcSyncStage::Done, None));
    let turn = s.turn(true);
    assert_eq!((turn.out, turn.back), (false, Some(after.octets())));
    assert_eq!((s.turn(true), s.busy()), (SyncTurn::default(), false));
}

/// The computer begins under the names this phone goes by.
#[test]
fn a_phone_is_asked_under_its_names() {
    let names = Names {
        service: "Desk",
        stores: ["People", "Dates", "Jottings"],
    };
    let (mut s, mut port) = (Syncs::default().over(Transport::Usb, true, names), Port::default());
    s.ask(false, false, None);
    s.lent(&service().octets());
    s.pump(&mut port);
    assert!(matches!(port.jobs.pop(), Some(Job::Sync { names: n, stores, .. }) if *n == names && stores.len() == 3));
}

/// Only a phone that needs a hardware version for it is asked for one.
#[test]
fn a_phone_that_needs_no_hardware_version_is_not_asked_for_one() {
    let usb = || Syncs::default().over(Transport::Usb, true, Names::default());
    for (mut s, needs) in [(usb(), true), (usb().unversioned(), false)] {
        let mut port = Port::default();
        s.ask(false, false, None);
        s.lent(&service().octets());
        s.pump(&mut port);
        assert!(matches!(port.jobs.pop(), Some(Job::Sync { versioned, .. }) if versioned == needs));
    }
}

#[test]
fn an_end_before_the_end_keeps_what_the_phone_has_said() {
    // the phone is in the middle of the service's entries
    let mut now = service();
    now.stores[0].entries[0].sent = true;
    (now.session.messages, now.session.stage) = (2, Stage::Results);
    let mut kept = now.clone();
    kept.session.stage = Stage::Ended;
    let left = || Err(JobError::Link(Error::Timeout(String::from("it left"))));
    for (on, result, why) in [
        (Some(true), Ok(Outcome::Synced(Synced::Ended)), words::ENDED),
        (Some(true), left(), words::ENDED),
        (Some(false), left(), words::CABLE_OUT),
        (
            Some(true),
            Err(JobError::Stopped(String::from("cancelled"))),
            words::STOPPED,
        ),
    ] {
        let (mut s, _) = under_way();
        s.sees(Some(true));
        s.sees(on);
        // of an earlier job, then of this one
        for (id, service) in [(JobId(7), Service::default()), (JOB, now.clone())] {
            let service = Standing(Box::new(service));
            s.update(Transport::Usb, &Update::Service { id, service });
        }
        assert_eq!(s.view_changed(), None);
        ends(&mut s, result);
        assert_eq!(s.view_changed(), view(PcSyncStage::Failed, Some(why)));
        assert_eq!(s.turn(true).back, Some(kept.octets()), "{why}");
    }
}

#[test]
fn nothing_goes_back_where_nothing_was_begun() {
    for (result, why) in [
        (Ok(Outcome::Synced(Synced::NotNow)), words::NOT_NOW),
        (
            Err(JobError::Link(Error::Timeout(String::from("nobody")))),
            words::SILENT,
        ),
        (
            Err(JobError::Irda(Error::NotFound(String::from("nobody")))),
            words::NOT_FOUND,
        ),
        (Err(JobError::Stopped(RESTORED.to_owned())), WENT_BACK),
    ] {
        let (mut s, _) = under_way();
        ends(&mut s, result);
        assert_eq!(s.view_changed(), view(PcSyncStage::Failed, Some(why)));
        assert_eq!((s.turn(true), s.busy()), (SyncTurn::default(), false), "{why}");
    }
}

#[test]
fn one_that_cannot_begin_says_why() {
    let mut s = Syncs::default();
    s.ask(false, false, None);
    assert_eq!(s.view_changed(), view(PcSyncStage::Failed, Some(words::NO_LINK)));
    assert!(!s.busy());

    let mut s = Syncs::default().over(Transport::Irda, false, Names::default());
    s.ask(false, false, None);
    s.lent(&[]);
    assert_eq!(s.view_changed(), view(PcSyncStage::Failed, Some(words::NO_SERVICE)));

    s.ask(false, false, None);
    s.lent(&service().octets());
    let mut port = Port {
        none: true,
        ..Port::default()
    };
    assert_eq!((s.pump(&mut port), s.busy()), (None, false));
    assert_eq!(s.view_changed(), view(PcSyncStage::Failed, Some(words::NO_LINK)));
}

#[test]
fn a_stop_and_a_snapshot_end_one_that_waits() {
    let mut s = Syncs::default().over(Transport::Usb, true, Names::default());
    assert_eq!(s.stop(), None);
    assert_eq!(s.view_changed(), None);
    s.ask(false, false, None);
    assert_eq!((s.stop(), s.busy()), (None, false));
    assert_eq!(s.view_changed(), view(PcSyncStage::Failed, Some(words::STOPPED)));
    // the copy asked for before it comes too late
    s.lent(&service().octets());
    assert!(!s.busy());
    s.ask(false, false, None);
    s.lent(&service().octets());
    s.restored();
    assert_eq!((s.turn(true), s.busy()), (SyncTurn::default(), false));
    assert_eq!(s.view_changed(), view(PcSyncStage::Failed, Some(WENT_BACK)));

    let (mut s, _) = under_way();
    assert_eq!(s.stop(), Some((Transport::Usb, JOB)));
    s.restored();
    assert!(s.busy(), "the job says its end itself");
}

#[test]
fn it_waits_for_a_tool_that_has_the_link() {
    let (mut s, _) = under_way();
    let note = |id, text: &str| Update::Note {
        id,
        text: text.to_owned(),
    };
    s.update(Transport::Usb, &note(JOB, "waiting for the cable"));
    assert_eq!(s.view_changed(), view(PcSyncStage::Waiting, Some(words::TOOL)));
    // another link's job of the same number, and another job
    s.update(Transport::Irda, &note(JOB, "found"));
    s.update(Transport::Usb, &note(JobId(2), "found"));
    assert_eq!(s.view_changed(), None);
    s.update(Transport::Usb, &note(JOB, "found"));
    assert_eq!(s.view_changed(), view(PcSyncStage::Running, None));
}

/// One whose phone needs a restart first, agreed to: the phone gets the version of its board, over `on`.
fn restarts(on: Transport) -> (Syncs, Transport, Job) {
    let (mut s, mut port) = (
        Syncs::default().over(on, true, Names::default()).of_board(Some("0660")),
        Port::default(),
    );
    s.ask(false, false, None);
    s.lent(&service().octets());
    assert_eq!(s.pump(&mut port), Some((on, JOB)));
    let result = Ok(Outcome::Synced(Synced::NoVersion));
    s.update(on, &Update::Finished { id: JOB, result });
    assert_eq!(s.view_changed(), view(PcSyncStage::NeedsRestart, Some(words::RESTART)));
    assert_eq!((s.turn(true), s.busy()), (SyncTurn::default(), false));
    s.ask(true, false, None);
    let (over, id) = s.pump(&mut port).expect("a job");
    assert_eq!((id, s.busy(), s.turn(true)), (JobId(2), true, SyncTurn::default()));
    assert_eq!(s.stop(), Some((over, id)));
    s.update(
        over,
        &Update::Started {
            id,
            what: String::new(),
        },
    );
    assert_eq!(s.view_changed(), view(PcSyncStage::Restarting, None));
    let job = port.jobs.pop().expect("its job");
    (s, over, job)
}

#[test]
fn a_phone_without_a_version_gets_one_once_the_person_agrees() {
    let gives = |job: &Job| matches!(job, Job::GiveVersion(v) if v == "0660");
    let (mut s, over, job) = restarts(Transport::Usb);
    assert!(over == Transport::Usb && matches!(&job, Job::OnUsb { job, .. } if gives(job)));
    let ends = |s: &mut Syncs, over, result| s.update(over, &Update::Finished { id: JobId(2), result });
    ends(&mut s, over, Ok(Outcome::Version(Given::GoesOff)));
    // it is off, and the PC is done: the page asks again once it is on
    assert_eq!((s.view_changed(), s.busy()), (None, false));
    s.ask(false, false, None);
    assert!(s.turn(true).asks);

    let (mut s, over, job) = restarts(Transport::Irda);
    assert!(over == Transport::Fbus && gives(&job));
    // the link the phone synchronises over says nothing of this job
    ends(&mut s, Transport::Irda, Ok(Outcome::Version(Given::GoesOff)));
    assert!(s.busy());
    ends(&mut s, over, Ok(Outcome::Version(Given::GoesOff)));
    assert_eq!(
        (s.stop(), s.view_changed()),
        (None, view(PcSyncStage::Failed, Some(words::STOPPED)))
    );

    let stopped = |why: &str| Err(JobError::Stopped(why.to_owned()));
    for (result, why) in [
        (Ok(Outcome::Version(Given::Has)), words::READY),
        (
            Err(JobError::Link(Error::Timeout(String::from("nobody")))),
            words::NO_RESTART,
        ),
        (stopped("cancelled"), words::STOPPED),
        (stopped(RESTORED), WENT_BACK),
    ] {
        let (mut s, over, _) = restarts(Transport::Usb);
        ends(&mut s, over, result);
        assert_eq!(
            (s.view_changed(), s.busy()),
            (view(PcSyncStage::Failed, Some(why)), false)
        );
    }
}

#[test]
fn a_phone_is_made_ready_for_its_own_program() {
    let air = |stage, why| view(stage, why).map(|v| PcSync { air: true, ..v });
    let ends = |s: &mut Syncs, id, result| s.update(Transport::Fbus, &Update::Finished { id, result });
    // the 3220's way: it synchronises with no computer
    let begun = || {
        let (mut s, mut port) = (Syncs::default(), Port::default());
        s.ask(false, true, None);
        assert_eq!(s.view_changed(), air(PcSyncStage::Waiting, None));
        assert_eq!(s.turn(true), SyncTurn::default(), "the service stays with the network");
        assert_eq!(s.pump(&mut port), Some((Transport::Fbus, JOB)));
        assert!(matches!(port.jobs.pop(), Some(Job::HasVersion)));
        (s, port)
    };
    let (mut s, _) = begun();
    ends(&mut s, JOB, Ok(Outcome::HasVersion(true)));
    assert_eq!((s.view_changed(), s.busy()), (air(PcSyncStage::Ready, None), false));

    let (mut s, mut port) = begun();
    ends(&mut s, JOB, Ok(Outcome::HasVersion(false)));
    assert_eq!(s.view_changed(), air(PcSyncStage::NeedsRestart, Some(words::RESTART)));
    s.ask(true, true, None);
    let (_, id) = s.pump(&mut port).expect("a job");
    assert!(matches!(port.jobs.pop(), Some(Job::GiveVersion(v)) if v == ASSUMED));
    s.update(
        Transport::Fbus,
        &Update::Started {
            id,
            what: String::new(),
        },
    );
    ends(&mut s, id, Ok(Outcome::Version(Given::GoesOff)));
    assert_eq!(
        (s.view_changed(), s.busy()),
        (air(PcSyncStage::Restarting, None), false)
    );

    let silent = Err(JobError::Link(Error::Timeout(String::from("nobody"))));
    for (result, why) in [
        (silent, words::SILENT),
        (Err(JobError::Stopped(String::from("cancelled"))), words::STOPPED),
        (Err(JobError::Stopped(RESTORED.to_owned())), WENT_BACK),
    ] {
        let (mut s, _) = begun();
        ends(&mut s, JOB, result);
        assert_eq!(s.view_changed(), air(PcSyncStage::Failed, Some(why)));
    }
}

/// One the person chose Bluetooth for, begun, of a phone whose first link is the USB cable.
fn on_air() -> (Syncs, Port) {
    let desk = Names {
        service: "Desk",
        stores: ["People", "Dates", "Jottings"],
    };
    let s = Syncs::default().over(Transport::Usb, true, Names::default());
    let (mut s, mut port) = (s.over(Transport::Bluetooth, false, desk), Port::default());
    assert_eq!(s.link(), Some(Transport::Usb));
    s.ask(false, false, Some(Via::Bluetooth));
    assert_eq!(s.link(), Some(Transport::Bluetooth));
    assert_eq!(s.view_changed(), by_air(PcSyncStage::Waiting, None));
    s.lent(&service().octets());
    assert_eq!(s.pump(&mut port), Some((Transport::Bluetooth, JOB)));
    (s, port)
}

fn by_air(stage: PcSyncStage, why: Option<&str>) -> Option<PcSync> {
    view(stage, why).map(|v| PcSync {
        over: Some(Via::Bluetooth),
        ..v
    })
}

#[test]
fn the_link_is_the_person_s_to_choose() {
    let (mut s, mut port) = on_air();
    assert!(matches!(
        port.jobs.pop(),
        Some(Job::Sync { on: Transport::Bluetooth, stores, names, .. }) if stores.len() == 2 && names.service == "Desk"
    ));
    let result = Ok(Outcome::Synced(Synced::Done(Box::new(service()))));
    s.update(Transport::Bluetooth, &Update::Finished { id: JOB, result });
    assert_eq!(s.view_changed(), by_air(PcSyncStage::Done, None));
    // one chosen is not kept for the next
    s.ask(false, false, None);
    assert_eq!(s.link(), Some(Transport::Usb));
    assert_eq!(s.view_changed(), view(PcSyncStage::Waiting, None));
    s.stop();
    s.view_changed();
    // a link it has not
    s.ask(false, false, Some(Via::Infrared));
    assert!(!s.busy());
    assert_eq!(s.view_changed().and_then(|v| v.why).as_deref(), Some(words::NO_LINK));
}

#[test]
fn what_the_phone_asks_over_bluetooth_is_said() {
    let (mut s, _) = on_air();
    let asks = |what| Update::Asks { id: JOB, what };
    let code = Ask::Code(String::from("1234"));
    for (what, stage, why) in [
        (
            Some(code),
            PcSyncStage::Waiting,
            Some("If the phone asks for a code, enter 1234. It waits only a short time."),
        ),
        (None, PcSyncStage::Running, None),
        (Some(Ask::Accept), PcSyncStage::Waiting, Some(words::ACCEPT)),
        (None, PcSyncStage::Running, None),
    ] {
        s.update(Transport::Bluetooth, &asks(what));
        assert_eq!(s.view_changed(), by_air(stage, why));
    }
}

#[test]
fn a_phone_that_does_not_let_the_computer_in_says_why() {
    for (t, why) in [
        (Trouble::NotFound, words::NOT_ON_AIR),
        (Trouble::NotTaken, words::NOT_ON_AIR),
        (Trouble::NotAccepted, words::NOT_ACCEPTED),
        (Trouble::NotPaired, words::NOT_ACCEPTED),
        (Trouble::WrongCode, words::WRONG_CODE),
        (Trouble::NoService, words::NO_LINK),
    ] {
        let (mut s, _) = on_air();
        let result = Err(JobError::Link(Error::Bluetooth(t)));
        s.update(Transport::Bluetooth, &Update::Finished { id: JOB, result });
        assert_eq!(s.view_changed(), by_air(PcSyncStage::Failed, Some(why)));
        assert_eq!((s.turn(true), s.busy()), (SyncTurn::default(), false), "{why}");
    }
    // one that had said something keeps it, though no cable says that the phone was there
    let (mut s, _) = on_air();
    let mut now = service();
    (now.session.messages, now.session.stage) = (2, Stage::Results);
    let standing = Standing(Box::new(now));
    s.update(
        Transport::Bluetooth,
        &Update::Service {
            id: JOB,
            service: standing,
        },
    );
    let result = Err(JobError::Link(Error::Timeout(String::from("it left"))));
    s.update(Transport::Bluetooth, &Update::Finished { id: JOB, result });
    assert_eq!(s.view_changed(), by_air(PcSyncStage::Failed, Some(words::ENDED)));
    assert!(s.turn(true).back.is_some());
}
