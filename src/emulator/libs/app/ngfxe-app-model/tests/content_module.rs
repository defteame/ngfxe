// SPDX-License-Identifier: MPL-2.0

//! The PC module natively (`ngfxe_app_model::content::module`): the exchanges a slice makes with the machine module's
//! far ends. Nothing wanted with nothing queued; a picture queued for a known build makes the flow's first job (who the
//! phone is, over the cable) want FBUS, its request sent only once the PC holds the cable, framed as a PC frames it; a
//! PC tool holding the cable reported in the job's words; a restore stopping the job with the reason; a phone with
//! unknown caps refused, nothing wanted; a standalone job refused on a link the board lacks, else wanting its link and
//! reporting its steps; new items taking the phone's Send by where their kind has it, the queued keeping theirs. The content is synthetic (`ngfxe-content`'s test helpers); the bytes' whole journey to a real
//! phone is the browser's test (`tests/tests/web_app.rs`).

use ngfxe_content::fixture as synth;

use std::time::Duration;

use ngfxe_app_model::content::cable::{PcIdent, Seen};
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::{ContentFile, QueueCmd, RefusedBy, Stage, Via};
use ngfxe_pc::Job;
use ngfxe_pc::fbus::Dialect;

/// The 6220's 04.08, as its image's identity spells it (the catalogue's test holds the spelling).
fn phone() -> PcIdent {
    PcIdent {
        product: String::from("RH-20"),
        version: String::from("a4.08"),
        links: [true, true],
    }
}

fn idle() -> [Seen; 2] {
    [Seen::default(), Seen::default()]
}

fn held_fbus() -> [Seen; 2] {
    [
        Seen {
            held: true,
            ..Seen::default()
        },
        Seen::default(),
    ]
}

const MS: Duration = Duration::from_millis(1);

#[test]
fn nothing_queued_nothing_wanted() {
    let mut m = PcModule::new(&phone());
    let x = m.exchange(MS, 26_000, &idle(), true);
    assert_eq!((x.want, x.out.clone()), ([false, false], [Vec::new(), Vec::new()]));
    assert!(x.lines.is_empty() && !m.busy());
    assert!(m.view_changed().is_none(), "no view before anything was added");
}

#[test]
fn a_picture_wants_the_cable_and_speaks_only_once_it_holds_it() {
    let mut m = PcModule::new(&phone());
    let ids = m.add(vec![ContentFile::new("NgPic.gif", synth::gif())]);
    assert_eq!(ids, [1]);
    let v = m.view_changed().expect("the queue changed");
    assert_eq!(v.items.len(), 1);
    assert_eq!(v.items[0].stage, Stage::Checked);
    assert!(m.busy());
    // the first exchange: the flow's first job queued (who the phone is, on FBUS), the cable wanted, nothing sent yet
    let x = m.exchange(MS, 100, &idle(), true);
    assert_eq!(x.want, [true, false]);
    assert!(x.out[0].is_empty(), "the PC does not hold the cable yet");
    assert!(
        x.lines
            .iter()
            .any(|l| l.starts_with("INSTALL   step 100 1 NgPic.gif: checked")),
        "{:#?}",
        x.lines
    );
    assert!(!x.lines.iter().any(|l| l.starts_with("PC  ")), "{:#?}", x.lines);
    // the far end gave it the cable: the job starts, its request goes out framed as FBUS frames it (0x1E, to the phone
    // 0x00 from the PC 0x0C)
    let x = m.exchange(2 * MS, 200, &held_fbus(), true);
    assert_eq!(x.want, [true, false]);
    assert!(x.out[0].starts_with(&[0x1E, 0x00, 0x0C]), "{:02X?}", x.out[0]);
    assert!(x.out[1].is_empty());
    assert!(
        x.lines
            .iter()
            .any(|l| l.starts_with("PC        step 200 FBUS job #1: ")),
        "{:#?}",
        x.lines
    );
}

#[test]
fn a_tool_s_hold_is_said_and_a_restore_stops_the_job_with_the_reason() {
    let mut m = PcModule::new(&phone());
    let _ = m.add(vec![ContentFile::new("NgPic.gif", synth::gif())]);
    let _ = m.exchange(MS, 100, &idle(), true);
    let waiting = [
        Seen {
            notes: vec![String::from(
                "waiting: a PC tool (ws page) has the FBUS cable; the job starts when the tool disconnects",
            )],
            ..Seen::default()
        },
        Seen::default(),
    ];
    let x = m.exchange(2 * MS, 200, &waiting, true);
    assert!(
        x.lines
            .iter()
            .any(|l| l == "PC        step 200 FBUS job #1: waiting: a PC tool (ws page) has the FBUS cable; the job starts when the tool disconnects"),
        "{:#?}",
        x.lines
    );
    let _ = m.exchange(3 * MS, 300, &held_fbus(), true);
    let restored = [
        Seen {
            held: true,
            replugged: true,
            ..Seen::default()
        },
        Seen::default(),
    ];
    let x = m.exchange(4 * MS, 400, &restored, true);
    assert!(
        x.lines
            .iter()
            .any(|l| l.starts_with("PC        step 400 FBUS job #1 failed: ") && l.contains("snapshot")),
        "{:#?}",
        x.lines
    );
}

#[test]
fn a_phone_whose_caps_are_not_known_is_refused_in_words() {
    let mut m = PcModule::new(&PcIdent {
        product: String::from("XX-9"),
        version: String::from("9.99"),
        links: [true, false],
    });
    let _ = m.add(vec![ContentFile::new("NgPic.gif", synth::gif())]);
    let x = m.exchange(MS, 100, &idle(), true);
    assert_eq!(x.want, [false, false], "nothing to send");
    let v = m.view();
    assert!(
        matches!(
            &v.items[0].stage,
            Stage::Refused {
                by: RefusedBy::Check,
                ..
            }
        ),
        "{:?}",
        v.items[0].stage
    );
    // the page's commands reach the flow: the finished cleared
    m.command(QueueCmd::Clear);
    assert!(m.view().items.is_empty());
}

/// A job given outside the flow (as the driver's test does): refused on a link the board lacks; on one it has, it wants
/// the cable, starts once the PC holds it, and a restore ends it, its start and end reported with its number.
#[test]
fn a_job_of_its_own_wants_its_link_and_its_steps_are_said() {
    let mut fbus_only = PcModule::new(&PcIdent {
        links: [true, false],
        ..phone()
    });
    assert_eq!(
        fbus_only.job(Job::Discover {
            timeout: Duration::from_secs(1)
        }),
        Err(String::from("this phone has no IrDA link"))
    );
    let mut m = PcModule::new(&phone());
    let id = m
        .job(Job::Identify {
            dialect: Dialect::Gnokii,
            boot_timeout: Duration::from_secs(1),
        })
        .expect("the FBUS link takes it");
    let x = m.exchange(MS, 100, &idle(), true);
    assert_eq!(x.want, [true, false], "{x:?}");
    assert!(x.out[0].is_empty(), "nothing sent before the PC holds the cable");
    assert!(m.busy());
    let mut lines = x.lines;
    let x = m.exchange(2 * MS, 200, &held_fbus(), true);
    assert!(!x.out[0].is_empty(), "its first request, once the PC holds the cable");
    lines.extend(x.lines);
    let restored = [
        Seen {
            held: true,
            replugged: true,
            ..Seen::default()
        },
        Seen::default(),
    ];
    lines.extend(m.exchange(3 * MS, 300, &restored, true).lines);
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("PC        step ") && l.contains(&format!(" FBUS job {id}: "))),
        "{lines:#?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with(&format!("PC        step 300 FBUS job {id} failed: ")) && l.contains("snapshot")),
        "{lines:#?}"
    );
    assert!(!m.busy(), "{lines:#?}");
}

#[test]
fn new_items_take_the_way_sent_by_and_the_queued_keep_theirs() {
    let mut m = PcModule::new(&phone());
    let _ = m.add(vec![ContentFile::new("first.gif", synth::gif())]);
    m.command(QueueCmd::Prefer {
        via: Some(Via::Infrared),
    });
    let _ = m.add(vec![ContentFile::new("second.gif", synth::gif())]);
    let v = m.view_changed().expect("the queue changed");
    let way = |i: usize| v.items[i].route.map(|k| v.items[i].routes[k].via);
    assert!(
        v.items[1].routes.iter().any(|r| r.via == Via::Infrared),
        "a picture goes by infrared too: {:?}",
        v.items[1].routes
    );
    // queued before the change: the build's first way, kept; queued after: infrared
    assert_eq!(way(0), Some(v.items[0].routes[0].via));
    assert_eq!(way(1), Some(Via::Infrared));
    // no way chosen: the build's first again
    m.command(QueueCmd::Prefer { via: None });
    let _ = m.add(vec![ContentFile::new("third.gif", synth::gif())]);
    let v = m.view_changed().expect("the queue changed");
    assert_eq!(v.items[2].route, Some(0));
}
