// SPDX-License-Identifier: MPL-2.0

//! The DSP choice in the core both apps run (in the browser, and natively in the desktop app). The tests on a die
//! drive the web worker's driver (`ngfxe_app_driver::driver::Phone`) natively, as the launcher powers a phone on; they
//! are ignored here and run by the default tier (`--ignored`).

use ngfxe_app_driver::dsp as web;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{AbortAt, DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::SessionInputs;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::in_process;

/// The core (`ngfxe_app_driver::dsp`) says of every DSP choice whether it is LLE mode, the mark its files carry and
/// whether the log names it; natively it offers LLE mode, as the LLE module does.
#[test]
fn the_core_names_each_dsp_and_its_artefacts() {
    for (d, lle, mark, named) in [
        (DspChoice::Hle, false, "", false),
        (DspChoice::Lle, true, "-lle", true),
        (DspChoice::Shadow, true, "-lle", true),
        (DspChoice::Null, false, "", true),
        (DspChoice::Replay(HostPath("t.mdi".to_owned())), false, "", true),
    ] {
        let n = d.name();
        assert_eq!(web::lle(&d), lle, "{n}: LLE mode");
        assert_eq!(web::mark(&d), mark, "{n}: its artefacts' mark");
        assert_eq!(web::running(&d).is_some(), named, "{n}: its name");
    }
    // natively the core has LLE mode (the session's), as the LLE module has
    const { assert!(web::AVAILABLE) };
    assert_eq!(web::choice(ngfxe_app_proto::protocol::DspMode::Lle), Ok(DspChoice::Lle));
    assert_eq!(ngfxe_app_shell::dsp::offered(), [DspChoice::Lle, DspChoice::Hle]);
}

/// A host for the worker's driver, natively: a wall clock the test moves, and what the driver posts, writes and
/// downloads, kept.
#[derive(Default)]
struct PageHost {
    wall: u64,
    log: Vec<String>,
    notices: Vec<String>,
    /// The notices that were errors (a page shows those as toasts).
    refused: Vec<String>,
    rewinds: Vec<(u64, String)>,
    files: Vec<String>,
    /// The replay log's bytes.
    replay: Vec<u8>,
    /// The page's downloads, each its name and bytes.
    downloads: Vec<(String, Vec<u8>)>,
}

impl PageHost {
    /// The downloads' names and sizes.
    fn downloaded(&self) -> Vec<(&str, usize)> {
        self.downloads.iter().map(|(n, b)| (n.as_str(), b.len())).collect()
    }
}

impl ngfxe_app_driver::driver::Host for PageHost {
    fn wall_us(&self) -> u64 {
        self.wall
    }
    fn unix(&self) -> i64 {
        1_790_000_000
    }
    fn post(&mut self, e: ngfxe_app_driver::driver::PageEvent) {
        use ngfxe_app_driver::driver::PageEvent;
        match e {
            PageEvent::Log { lines } => self.log.extend(lines),
            PageEvent::Notice(n) => {
                if n.error {
                    self.refused.push(n.text.clone());
                }
                self.notices.push(n.text);
            }
            PageEvent::Rewind { step, path, .. } => self.rewinds.push((step, path)),
            _ => {}
        }
    }
    fn frame(&mut self, _: &ngfxe_app_driver::driver::FrameHeader, _: &[u8]) {}
    fn pcm(&mut self, _: u64, _: &[i16], _: &[i16]) {}
    fn audio_flush(&mut self) {}
    fn persist(
        &mut self,
        _: &ngfxe_app_driver::driver::Persist<'_>,
    ) -> Result<ngfxe_app_driver::driver::Given, String> {
        Ok(ngfxe_app_driver::driver::Given::Kept)
    }
    fn job(&mut self, j: ngfxe_app_driver::driver::Job) {
        use ngfxe_app_driver::driver::Job;
        match j {
            Job::Write { path, .. }
            | Job::Cache { path, .. }
            | Job::Snapshot { path, .. }
            | Job::Capture { path, .. } => self.files.push(path),
            Job::ReplayOpen { path, header } => {
                self.files.push(path);
                self.replay = header;
            }
            Job::Replay(b) => self.replay.extend_from_slice(&b),
            Job::Log { .. } | Job::Supplied { .. } | Job::Add { .. } | Job::Remove { .. } => {}
        }
    }
    fn download(&mut self, name: &str, bytes: Vec<u8>) {
        self.downloads.push((name.to_owned(), bytes));
    }
    fn storage_waits(&self) -> bool {
        false
    }
}

/// The data abort the rewind test injects (`--abort-at`): past the start-up tune, the ring's second capture and the
/// text message's delivery (at ~296 M steps).
const ABORT_AT: u64 = 350_000_000;
/// A text message from the page, once 04.08 is on the network and paged in DRX through its own DSP code (its location
/// update's channel released at ~197 M steps, DRX from ~227 M), before the abort.
const SMS_AT: u64 = 230_000_000;
/// The network's line for a message delivered to the phone.
const DELIVERED: &str = "NET  sms delivered to the phone";

/// The web core's LLE phone on RH-20 04.08 with the cell names its files as the desktop does: only the log's `DSP`
/// line reports the mode; no note beside the replay log; it registers and takes a text message through its own DSP
/// code; *Save snapshot* writes `snap-lle-*`; the start-up tune (the DSP's synthesiser) is kept whole as a WAV in
/// `sounds/`; a data abort at `ABORT_AT` makes the rewind ring write `rewind-lle-*`, named for the time. The page gets
/// each.
#[test]
#[ignore = "gate: a real die (cargo xtask validate --tier default)"]
#[allow(
    clippy::large_stack_frames,
    reason = "a test thread's frame: the launch (the options and the inputs by value) beside the phone the open \
              returns; the test harness's threads have 2 MiB"
)]
fn the_web_cores_lle_phone_names_its_artefacts_and_keeps_its_sounds_as_the_desktop_does() {
    use ngfxe_app_driver::driver::{Launch, Next, Phone};
    use ngfxe_app_model::command::PhoneCmd;
    use ngfxe_hostlink::TcpEndpoint;
    let test = "web_dsp::the_web_cores_lle_phone_names_its_artefacts_and_keeps_its_sounds_as_the_desktop_does";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    // the launcher's LLE phone (the web core's `power_on`), with the cell the default options name
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    options.machine.dsp = DspChoice::Lle;
    options.machine.abort_at = Some(AbortAt {
        step: ABORT_AT,
        fetch: false,
    });
    let launch = Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(std::fs::read(&die).expect("the die"))),
            builtin_signatures: true,
            ..SessionInputs::default()
        },
        face: ngfxe_app_proto::face::Face::default(),
        map: ngfxe_app_model::keymap::KeyMap::builtin(),
        dir: String::from("phone"),
        keep: None,
        as_kept: true,
        replay: Some(String::from("phone/replays/1/session.ngrl")),
        snapshots: Vec::new(),
        sound: false,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        moment: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 20,
        buzzer: ngfxe_app_model::options::BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        fast_start: None,
        ports: ngfxe_app_driver::driver::Ports::default(),
    };
    let mut h = PageHost::default();
    let mut p: Phone<TcpEndpoint> = Phone::open(launch, &mut h).unwrap_or_else(|e| panic!("{test}: {e:?}"));
    assert_eq!(p.dsp(), &DspChoice::Lle);
    p.command(PhoneCmd::FullSpeed(true), &mut h);
    // a slice at a time; a phone that stops running (its run over, broken) ends the loops
    let step = |p: &mut Phone<TcpEndpoint>, h: &mut PageHost| -> bool {
        match p.step(h) {
            Next::Sleep(us) => h.wall += us,
            Next::Yield => h.wall += 1_000,
            Next::Wait => return false,
        }
        matches!(p.state(), ngfxe_app_model::command::PhoneState::Running)
    };
    let mut registered = None;
    let mut sms_sent = false;
    let (mut delivered_at, mut seen) = (None, 0);
    let on_network = |p: &Phone<TcpEndpoint>, at: &mut Option<u64>| {
        if at.is_none() && p.session().status().network.registered {
            *at = Some(p.session().steps());
        }
    };
    while p.session().steps() < 120_000_000 {
        assert!(
            step(&mut p, &mut h),
            "{test}: the phone stopped at {}: {:?}",
            p.session().steps(),
            p.state()
        );
        on_network(&p, &mut registered);
    }
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    let end = ABORT_AT + 20_000_000;
    while p.session().steps() < end && h.rewinds.is_empty() && step(&mut p, &mut h) {
        on_network(&p, &mut registered);
        if delivered_at.is_none() && h.log[seen..].iter().any(|l| l.starts_with(DELIVERED)) {
            delivered_at = Some(p.session().steps());
        }
        seen = h.log.len();
        if !sms_sent && p.session().steps() >= SMS_AT {
            p.command(
                PhoneCmd::Sms {
                    from: "+15550100".to_owned(),
                    text: "hello".to_owned(),
                    flash: false,
                },
                &mut h,
            );
            sms_sent = true;
        }
    }
    // a little past the abort: its capture written
    let until = p.session().steps() + 1_000_000;
    while p.session().steps() < until && step(&mut p, &mut h) {}
    let downloaded = h.downloaded();
    say(&format!(
        "{test}: notices {:?}; files {:?}; downloads {:?}; rewinds {:?}",
        h.notices, h.files, downloaded, h.rewinds
    ));
    let dsp_line = h
        .log
        .iter()
        .find(|l| l.starts_with("DSP "))
        .cloned()
        .unwrap_or_default();
    assert!(
        dsp_line.contains("--dsp lle: the phone's own DSP code") && dsp_line.contains("phone/sounds"),
        "{test}: the log's DSP line: {dsp_line:?}"
    );
    assert!(
        !h.notices.iter().any(|n| n.starts_with("DSP")),
        "{test}: {:?}",
        h.notices
    );
    assert!(
        h.notices
            .iter()
            .any(|n| n.starts_with("Text message from +15550100 on its way")),
        "{test}: the message taken, not refused: {:?}",
        h.notices
    );
    let delivered = h.log.iter().find(|l| l.starts_with(DELIVERED)).cloned();
    say(&format!(
        "{test}: registered at step {registered:?}; the message sent at {SMS_AT}: {delivered:?} (seen at step \
         {delivered_at:?})"
    ));
    assert!(
        registered.is_some_and(|at| at < SMS_AT),
        "{test}: the phone not on the network through its own DSP code by step {SMS_AT}"
    );
    assert!(
        delivered.is_some_and(|l| l.contains("+15550100")),
        "{test}: the message not delivered through the phone's own DSP code by the abort at {ABORT_AT}"
    );
    assert!(
        !h.files.iter().any(|f| f.ends_with("dsp-lle.txt")),
        "{test}: {:?}",
        h.files
    );
    let snap = h
        .files
        .iter()
        .find(|f| f.starts_with("phone/snapshots/snap-lle-") && f.ends_with(".snap"));
    assert!(snap.is_some(), "{test}: {:?}", h.files);
    assert!(
        downloaded
            .iter()
            .any(|(n, len)| n.starts_with("snap-lle-") && *len > 1_000_000),
        "{test}: {downloaded:?}"
    );
    let take = downloaded
        .iter()
        .find(|(n, _)| n.starts_with("sound-lle-") && n.ends_with(".wav"));
    assert!(
        take.is_some_and(|(_, len)| *len > 44 + 2 * 16_000),
        "{test}: the start-up tune kept whole: {downloaded:?}"
    );
    assert!(
        h.files
            .iter()
            .any(|f| f.starts_with("phone/sounds/sound-lle-") && f.ends_with(".wav")),
        "{test}: {:?}",
        h.files
    );
    let (_, path) = h
        .rewinds
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("{test}: no rewind capture"));
    assert!(
        path == "phone/snapshots/rewind-lle-20260921-141320.snap",
        "{test}: {path}"
    );
    assert!(h.files.contains(&path), "{test}: {:?}", h.files);
}

/// The network's line for a settings message the service centre took (the welcome's, or a command's).
const SETTINGS_QUEUED: &str = "NET  settings for the phone from ";

/// One phone of the settings test: its build, cell, internet option and push-to-talk service; the command, its answer
/// (or the answer's start) and whether that is an error; the settings messages the network takes for it and their
/// short messages, the welcome apart ([`welcome`]).
struct SettingsCase {
    build: &'static str,
    cell: bool,
    internet: ngfxe_emu_proto::options::Internet,
    poc: bool,
    what: ngfxe_app_model::settings::SettingsKind,
    answer: &'static str,
    error: bool,
    queued: usize,
    parts: usize,
}

/// The welcome (messages, short messages) a build's phone gets after its first registration on a GPRS cell with the
/// operator's internet (`poc`: with push-to-talk): the 6610i's internet and MMS settings, two of two; the 6220's one
/// document of three; the 5140's one of four with the push-to-talk client's application.
fn welcome(build: &str, poc: bool) -> (usize, usize) {
    match build {
        "rm37-0440" => (2, 4),
        "npl5-v0317" if poc => (1, 4),
        _ => (1, 3),
    }
}

/// Each settings command, on dies of each kind (HLE except the 5140), sends what the phone's firmware takes (the OTA
/// settings format, or OMA client provisioning authenticated by the network PIN) and says what its screen will show.
/// Push-to-talk settings are not sent to a phone without the client or with the service off; with the operator's
/// internet off or no network nothing is sent, and the error points to the app's Configuration.
#[test]
#[ignore = "gate: a real die (cargo xtask validate --tier default)"]
#[allow(
    clippy::large_stack_frames,
    reason = "a test thread's frame: the launch (the options and the inputs by value) beside the phone the open \
              returns; the test harness's threads have 2 MiB"
)]
fn the_web_cores_settings_command_answers_what_is_true_of_the_phone() {
    use ngfxe_app_driver::driver::{Launch, Next, Phone};
    use ngfxe_app_model::command::PhoneCmd;
    use ngfxe_app_model::settings::{self as words, SettingsKind};
    use ngfxe_emu_proto::options::Internet;
    use ngfxe_hostlink::TcpEndpoint;
    let test = "web_dsp::the_web_cores_settings_command_answers_what_is_true_of_the_phone";
    let on = |build, poc, what, answer, queued, parts| SettingsCase {
        build,
        cell: true,
        internet: Internet::Operator,
        poc,
        what,
        answer,
        error: false,
        queued,
        parts,
    };
    let refused = |build, cell, internet, poc, what, answer| SettingsCase {
        build,
        cell,
        internet,
        poc,
        what,
        answer,
        error: true,
        queued: 0,
        parts: 0,
    };
    let cases = [
        // the WAP 1.x phone takes the OTA settings format: everything it takes is the internet settings and, the cell
        // having the MMSC, the MMS settings in a message of their own (`MMSURL`), two messages of two short messages;
        // it shows "Service settings received", then "Multimedia settings received" [C:run, 04.40]
        on(
            "rm37-0440",
            false,
            SettingsKind::All,
            "The operator sends its internet and multimedia settings: on each note, press Options, then Save.",
            2,
            4,
        ),
        on(
            "rm37-0440",
            false,
            SettingsKind::Mms,
            "The operator sends its multimedia settings: on \"Multimedia settings received\", press Options, then \
             Save.",
            1,
            2,
        ),
        // the WAP 2.0 phone takes authenticated OMA client provisioning: one document, the MMS application `w4` in
        // it — three short messages, one note, "Connection settings received" [C:run, 06.34]
        on(
            "rh20-0634",
            false,
            SettingsKind::All,
            "The operator sends its internet and multimedia settings: on \"Connection settings received\", press \
             Options, then Save.",
            1,
            3,
        ),
        on(
            "rh20-0634",
            false,
            SettingsKind::Internet,
            "The operator sends its internet settings: on \"Connection settings received\", press Options, then Save.",
            1,
            3,
        ),
        // the 5140's push-to-talk client: its application `w9002` in the document, three short messages since the
        // network is called "ngfxe" (365 octets; 410 in four under "ngfxe Test Net") [C:run, 3.17]
        on(
            "npl5-v0317",
            true,
            SettingsKind::Ptt,
            "The operator sends its push-to-talk settings: on \"Connection settings received\", press Options, then \
             Save.",
            1,
            3,
        ),
        // a phone without the client, and the service off: nothing sent
        refused(
            "rh20-0634",
            true,
            Internet::Operator,
            true,
            SettingsKind::Ptt,
            words::NO_PTT,
        ),
        refused(
            "npl5-v0317",
            true,
            Internet::Operator,
            false,
            SettingsKind::Ptt,
            words::NO_PTT_SERVICE,
        ),
        refused(
            "rh20-0634",
            true,
            Internet::Off,
            false,
            SettingsKind::All,
            words::NO_INTERNET,
        ),
        refused(
            "rh20-0634",
            false,
            Internet::Off,
            false,
            SettingsKind::All,
            words::NO_NETWORK,
        ),
    ];
    for c in cases {
        let what = format!(
            "{} (cell {}, internet {:?}, push-to-talk {}): {:?}",
            c.build, c.cell, c.internet, c.poc, c.what
        );
        let Some(die) = ngfxe_tests::die_or_skip(test, c.build) else {
            return;
        };
        let mut options = SessionOptions::default();
        options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
        options.net.cell.on = c.cell;
        options.net.cell.gprs = c.internet != Internet::Off;
        options.net.cell.internet = c.internet;
        options.net.cell.poc = c.poc;
        // the 5140 runs its DSP's own code alone (the stand-in knows the first MDI layout alone)
        if c.build == "npl5-v0317" {
            options.machine.dsp = DspChoice::Lle;
        }
        let launch = Launch {
            options,
            inputs: SessionInputs {
                image: Some(Ok(std::fs::read(&die).expect("the die"))),
                builtin_signatures: true,
                ..SessionInputs::default()
            },
            face: ngfxe_app_proto::face::Face::default(),
            map: ngfxe_app_model::keymap::KeyMap::builtin(),
            dir: String::from("phone"),
            keep: None,
            as_kept: true,
            replay: None,
            snapshots: Vec::new(),
            sound: false,
            keep_live: false,
            xlat_profiles: Vec::new(),
            xlat_store: None,
            moment: None,
            plugs: Vec::new(),
            sensors: Vec::new(),
            left: None,
            takes: Vec::new(),
            sounds_kept: 20,
            buzzer: ngfxe_app_model::options::BuzzerChoice::default(),
            ota: Vec::new(),
            mailbox: None,
            fast_start: None,
            ports: ngfxe_app_driver::driver::Ports::default(),
        };
        let mut h = PageHost::default();
        let mut p: Phone<TcpEndpoint> = Phone::open(launch, &mut h).unwrap_or_else(|e| panic!("{test}: {what}: {e:?}"));
        p.command(PhoneCmd::FullSpeed(true), &mut h);
        let step = |p: &mut Phone<TcpEndpoint>, h: &mut PageHost| -> bool {
            match p.step(h) {
                Next::Sleep(us) => h.wall += us,
                Next::Yield => h.wall += 1_000,
                Next::Wait => return false,
            }
            matches!(p.state(), ngfxe_app_model::command::PhoneState::Running)
        };
        // to the idle screen and, with a cell, onto the network (both by 450 M steps on these builds), and on until the
        // phone's programs are up: before that the network holds what is for them, and the answer says so
        while p.session().steps() < 450_000_000 || p.session().network().is_some_and(|n| n.programs_wait) {
            assert!(
                step(&mut p, &mut h),
                "{test}: {what}: the phone stopped at {}",
                p.session().steps()
            );
        }
        assert_eq!(
            p.session().status().network.registered,
            c.cell,
            "{test}: {what}: on the network"
        );
        let (before, refused) = (h.notices.len(), h.refused.len());
        p.command(PhoneCmd::Settings(c.what), &mut h);
        let said: Vec<String> = h.notices[before..].to_vec();
        assert_eq!(said.len(), 1, "{test}: {what}: one answer to the command: {said:?}");
        assert!(said[0].starts_with(c.answer), "{test}: {what}: {said:?}");
        assert_eq!(
            h.refused.len() - refused,
            usize::from(c.error),
            "{test}: {what}: an error where nothing was sent"
        );
        // what the network did with it: 2,000 M steps more (a message's two parts arrive within 330 M, and the
        // command's wait behind the welcome's)
        let end = p.session().steps() + 2_000_000_000;
        while p.session().steps() < end {
            assert!(
                step(&mut p, &mut h),
                "{test}: {what}: the phone stopped at {}",
                p.session().steps()
            );
        }
        let queued = h.log.iter().filter(|l| l.starts_with(SETTINGS_QUEUED)).count();
        let delivered = h
            .log
            .iter()
            .filter(|l| l.starts_with("NET  settings delivered to the phone"))
            .count();
        say(&format!(
            "{test}: {what}: {:?}; the network took {queued} message(s) and delivered {delivered} part(s)",
            said[0]
        ));
        let (w, wp) = if c.cell && c.internet != Internet::Off {
            welcome(c.build, c.poc)
        } else {
            (0, 0)
        };
        assert_eq!(
            queued,
            w + c.queued,
            "{test}: {what}: settings messages the network took"
        );
        assert_eq!(delivered, wp + c.parts, "{test}: {what}: every part delivered");
        assert!(
            !h.log.iter().any(|l| l.contains("this network has no internet")),
            "{test}: {what}: a command the driver refuses never reaches the network"
        );
    }
}

/// The web core's LLE replay log replays to its machine: the LLE phone on 04.08, keys pressed as a person presses them,
/// saved mid-run; its replay log (the header and every record, as the keeper writes them), run again in process by
/// `ngfxe run --replay`, gives the session's snapshot byte for byte.
#[test]
#[ignore = "gate: a real die (cargo xtask validate --tier default)"]
#[allow(
    clippy::large_stack_frames,
    reason = "a test thread's frame: the launch (the options and the inputs by value) beside the phone the open \
              returns; the test harness's threads have 2 MiB"
)]
fn the_web_cores_lle_log_replays_to_its_machine_natively() {
    use ngfxe_app_driver::driver::{Launch, Next, Phone};
    use ngfxe_app_model::command::PhoneCmd;
    use ngfxe_app_shell::image::{PhoneImage, identify_bytes};
    use ngfxe_hostlink::TcpEndpoint;
    let test = "web_dsp::the_web_cores_lle_log_replays_to_its_machine_natively";
    let Some(die) = ngfxe_tests::die_or_skip(test, "rh20-0408") else {
        return;
    };
    let bytes = std::fs::read(&die).expect("the die");
    let mut img = PhoneImage::at(&die);
    identify_bytes(&mut img, &bytes);
    let face = img.machine.as_ref().map(|m| m.face.clone()).expect("the phone's face");
    let mut options = SessionOptions::default();
    options.media.image = Some(ImageSource::Flash(HostPath(die.display().to_string())));
    options.machine.dsp = DspChoice::Lle;
    let launch = Launch {
        options,
        inputs: SessionInputs {
            image: Some(Ok(bytes)),
            builtin_signatures: true,
            ..SessionInputs::default()
        },
        face: face.clone(),
        map: ngfxe_app_model::keymap::KeyMap::builtin(),
        dir: String::from("phone"),
        keep: None,
        as_kept: true,
        replay: Some(String::from("phone/replays/1/session.ngrl")),
        snapshots: Vec::new(),
        sound: false,
        keep_live: false,
        xlat_profiles: Vec::new(),
        xlat_store: None,
        moment: None,
        plugs: Vec::new(),
        sensors: Vec::new(),
        left: None,
        takes: Vec::new(),
        sounds_kept: 20,
        buzzer: ngfxe_app_model::options::BuzzerChoice::default(),
        ota: Vec::new(),
        mailbox: None,
        fast_start: None,
        ports: ngfxe_app_driver::driver::Ports::default(),
    };
    let mut h = PageHost::default();
    let mut p: Phone<TcpEndpoint> = Phone::open(launch, &mut h).unwrap_or_else(|e| panic!("{test}: {e:?}"));
    p.command(PhoneCmd::FullSpeed(true), &mut h);
    let to = |p: &mut Phone<TcpEndpoint>, h: &mut PageHost, steps: u64| {
        while p.session().steps() < steps {
            match p.step(h) {
                Next::Sleep(us) => h.wall += us,
                Next::Yield => h.wall += 1_000,
                Next::Wait => panic!("{test}: the phone stopped at {}", p.session().steps()),
            }
        }
    };
    // from the idle screen: the menu, down, then back (each key held 300 ms of machine time, as the menus hold one)
    to(&mut p, &mut h, 200_000_000);
    for (i, name) in ["lsk", "down", "down", "end"].into_iter().enumerate() {
        let key = face.key(name).unwrap_or_else(|| panic!("{test}: no {name}"));
        p.command(PhoneCmd::Hold { key, ms: 300 }, &mut h);
        let at = 200_000_000 + (i as u64 + 1) * 26_000_000;
        to(&mut p, &mut h, at);
    }
    p.command(PhoneCmd::SaveSnapshot, &mut h);
    let (name, saved) = h
        .downloads
        .iter()
        .find(|(n, _)| n.starts_with("snap-lle-"))
        .cloned()
        .unwrap_or_else(|| panic!("{test}: no snapshot"));
    let end = p.session().steps() + 1_000_000;
    to(&mut p, &mut h, end);
    // the log run again, in process, to the session's end: the replayed save beside --snapshot-out
    let scratch = TempDir::new("web-dsp-replay").expect("a scratch directory");
    let dir = scratch.path();
    let log = dir.join("session.ngrl");
    std::fs::write(&log, &h.replay).expect("the log");
    let out = dir.join("replay.snap");
    let (code, so, se) = in_process(&[
        "run",
        "--flash",
        &die.display().to_string(),
        "--replay",
        &log.display().to_string(),
        "--steps",
        &end.to_string(),
        "--snapshot-out",
        &out.display().to_string(),
        "--quiet",
    ]);
    assert_eq!(code, 0, "{test}: ngfxe run --replay: {so}\n{se}");
    let replayed: Vec<_> = std::fs::read_dir(dir)
        .expect("the folder")
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("replay-"))
        })
        .collect();
    assert_eq!(replayed.len(), 1, "{test}: the replayed save: {replayed:?}");
    let again = std::fs::read(&replayed[0]).expect("the replayed save");
    say(&format!(
        "{test}: the session's {name} ({} B) and the replay's {} ({} B): {}",
        saved.len(),
        replayed[0].display(),
        again.len(),
        if again == saved {
            "the same, byte for byte"
        } else {
            "DIFFERENT"
        }
    ));
    assert!(again == saved, "{test}: the replayed save is not the session's");
}
