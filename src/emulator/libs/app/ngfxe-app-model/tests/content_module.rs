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

use ngfxe_app_model::content::cable::{LINKS, PcIdent, Seen};
use ngfxe_app_model::content::headset::{HeadsetCmd, HeadsetView};
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::{ContentFile, QueueCmd, RefusedBy, Stage, Via};
use ngfxe_pc::Job;
use ngfxe_pc::fbus::Dialect;

/// The 6220's 04.08, as its image's identity spells it (the catalogue's test holds the spelling).
fn phone() -> PcIdent {
    PcIdent {
        product: String::from("RH-20"),
        version: String::from("a4.08"),
        links: links(&[FBUS, IRDA]),
        memory: false,
    }
}

/// The links by their places in an exchange.
const FBUS: usize = 0;
const IRDA: usize = 1;
const BLUETOOTH: usize = 2;

/// `links` and no other.
fn links(on: &[usize]) -> [bool; LINKS] {
    std::array::from_fn(|k| on.contains(&k))
}

/// News on one link and on no other.
fn news(link: usize, s: Seen) -> [Seen; LINKS] {
    let mut all = idle();
    all[link] = s;
    all
}

fn idle() -> [Seen; LINKS] {
    <[Seen; LINKS]>::default()
}

fn held_fbus() -> [Seen; LINKS] {
    news(
        FBUS,
        Seen {
            held: true,
            ..Seen::default()
        },
    )
}

const MS: Duration = Duration::from_millis(1);

/// A headset comes beside the PC and goes again, each told once; its button does nothing with no phone at it. A board
/// without Bluetooth has none.
#[test]
fn a_headset_comes_and_goes() {
    let near = |on| HeadsetCmd::Near { on };
    let mut m = PcModule::new(&phone());
    m.headset(near(true));
    assert_eq!(m.headset_changed(), None, "no Bluetooth");

    let mut m = PcModule::new(&PcIdent {
        links: [true; LINKS],
        ..phone()
    });
    m.headset(near(false));
    assert_eq!(m.headset_changed(), None, "there was none");
    let sends = links(&[IRDA]);
    assert_eq!(m.exchange(MS, 100, &idle(), true).there, sends, "for its files alone");

    m.headset(near(true));
    let here = HeadsetView {
        near: true,
        ..HeadsetView::default()
    };
    assert_eq!((m.headset_changed(), m.headset_changed()), (Some(here), None));
    m.headset(near(true));
    m.headset(HeadsetCmd::Press);
    assert_eq!(m.headset_changed(), None);
    let x = m.exchange(MS * 2, 200, &idle(), true);
    assert_eq!(
        (x.want, x.there),
        ([false; LINKS], links(&[IRDA, BLUETOOTH])),
        "it waits for the phone"
    );
    assert!(!m.busy() && x.lines.is_empty(), "{:?}", x.lines);

    m.headset(near(false));
    assert_eq!(m.headset_changed(), Some(HeadsetView::default()));
}

#[test]
fn nothing_queued_nothing_wanted() {
    let mut m = PcModule::new(&phone());
    let x = m.exchange(MS, 26_000, &idle(), true);
    assert_eq!((x.want, x.out.clone()), (links(&[]), <[Vec<u8>; LINKS]>::default()));
    assert_eq!(x.there, links(&[IRDA]), "it is there for the files the phone sends");
    assert!(x.lines.is_empty() && !m.busy());
    let r = m.received_changed().expect("the PC says that it listens");
    assert!(r.files.is_empty(), "{r:?}");
    assert!(m.view_changed().is_none(), "no view before anything was added");

    // the 3220 has no infrared, and no file was seen to come from it
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-37"),
        version: String::from("06.22"),
        links: links(&[FBUS]),
        memory: false,
    });
    let x = m.exchange(MS, 26_000, &idle(), true);
    assert_eq!((x.want, x.there), ([false; LINKS], [false; LINKS]));
    assert!(m.received_changed().is_none());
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
    assert_eq!(x.want, links(&[FBUS]));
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
    assert_eq!(x.want, links(&[FBUS]));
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
    let waiting = news(
        FBUS,
        Seen {
            notes: vec![String::from(
                "waiting: a PC tool (ws page) has the FBUS cable; the job starts when the tool disconnects",
            )],
            ..Seen::default()
        },
    );
    let x = m.exchange(2 * MS, 200, &waiting, true);
    assert!(
        x.lines
            .iter()
            .any(|l| l == "PC        step 200 FBUS job #1: waiting: a PC tool (ws page) has the FBUS cable; the job starts when the tool disconnects"),
        "{:#?}",
        x.lines
    );
    let _ = m.exchange(3 * MS, 300, &held_fbus(), true);
    let restored = news(
        FBUS,
        Seen {
            held: true,
            replugged: true,
            ..Seen::default()
        },
    );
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
        links: links(&[FBUS]),
        memory: false,
    });
    let _ = m.add(vec![ContentFile::new("NgPic.gif", synth::gif())]);
    let x = m.exchange(MS, 100, &idle(), true);
    assert_eq!(x.want, links(&[]), "nothing to send");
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

/// A phone whose software sends files, and the PC that is there for it from its start.
#[cfg(feature = "wd2")]
mod sent {
    use super::*;
    use ngfxe_app_model::content::cable::Exchanged;
    use ngfxe_app_model::content::received::Arriving;
    use ngfxe_pc::io::{Io, Task};
    use ngfxe_pc::irda::{Options, Peer, send};

    /// The 6600's V 5.53.0, as its image's identity spells it.
    fn sender() -> PcIdent {
        PcIdent {
            product: String::from("NHL-10"),
            version: String::from("5.53.0"),
            links: links(&[FBUS, IRDA]),
            memory: false,
        }
    }

    /// The phone at the infrared's other end, in slices of a millisecond.
    struct Phone {
        io: Io,
        at: u64,
        heard: Vec<u8>,
        lines: Vec<String>,
        busy: u32,
    }

    impl Phone {
        fn sends(&self, name: &'static str, bytes: &[u8]) -> Task<bool> {
            let opts = Options {
                seed: 99,
                log: None,
                raw: false,
            };
            let (mut p, bytes) = (Peer::new(self.io.clone(), opts), bytes.to_vec());
            let within = Duration::from_secs(30);
            Task::new(async move { send(&mut p, &bytes, name, None, within, 65_535).await.is_ok() })
        }

        /// One slice, with the phone's side of it; what the PC answered.
        fn slice(&mut self, m: &mut PcModule, sending: &mut Task<bool>, done: &mut Option<bool>) -> Exchanged {
            self.at += 1;
            let now = MS * u32::try_from(self.at).unwrap_or(u32::MAX);
            self.io.tick(now);
            if !self.heard.is_empty() {
                self.io.input(now, &self.heard);
            }
            if done.is_none() {
                *done = sending.poll(&self.io);
            }
            let ir = Seen {
                held: true,
                bytes: self.io.output(),
                ..Seen::default()
            };
            let x = m.exchange(now, self.at * 13_000, &news(IRDA, ir), true);
            assert_eq!(x.there, links(&[IRDA]), "it stays there for the phone");
            self.heard.clone_from(&x.out[1]);
            self.lines.extend_from_slice(&x.lines);
            self.busy += u32::from(m.busy());
            x
        }
    }

    #[test]
    fn a_phone_that_sends_files_finds_the_pc() {
        let mut m = PcModule::new(&sender());
        let v = m.received_changed().expect("the PC says that it listens");
        assert_eq!((v.pc.as_str(), v.files.len()), ("ngfxe PC", 0));
        let x = m.exchange(MS, 100, &idle(), true);
        assert_eq!((x.want, x.there), (links(&[]), links(&[IRDA])));
        assert!(!m.busy() && x.lines.is_empty(), "nothing is under way");

        // its person sends a business card
        let card = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Tester;Iris\r\nEND:VCARD\r\n";
        let mut phone = Phone {
            io: Io::new(Duration::ZERO),
            at: 1,
            heard: Vec::new(),
            lines: Vec::new(),
            busy: 0,
        };
        let (mut sending, mut done) = (phone.sends("Tester Iris.vcf", card), None);
        while (done.is_none() || m.busy()) && phone.at < 60_000 {
            phone.slice(&mut m, &mut sending, &mut done);
        }
        assert_eq!(done, Some(true), "{:#?}", phone.lines);
        assert!(
            phone.busy > 0 && !m.busy(),
            "work while the phone talked with it, none after"
        );
        let v = m.received_changed().expect("a file came");
        assert_eq!(v.files.len(), 1);
        assert_eq!(
            (v.files[0].name.as_deref(), &v.files[0].stage),
            (Some("Tester Iris.vcf"), &Arriving::Here)
        );
        assert_eq!(m.received().file("received/1").map(|f| f.bytes), Some(&card[..]));
        let said: Vec<&str> = phone
            .lines
            .iter()
            .filter_map(|l| l.split_once(" IrDA: "))
            .map(|l| l.1)
            .collect();
        assert_eq!(
            said,
            [format!("a file from the phone: {} bytes", card.len())],
            "and not whose card it is"
        );

        // a picture, and the phone goes back to a snapshot half-way
        let (mut sending, mut done) = (phone.sends("Image001.jpg", &[7].repeat(60_000)), None);
        while !m.received().coming_now() && phone.at < 120_000 {
            phone.slice(&mut m, &mut sending, &mut done);
        }
        let restored = Seen {
            held: true,
            replugged: true,
            ..Seen::default()
        };
        let now = MS * u32::try_from(phone.at + 1).unwrap_or(u32::MAX);
        let x = m.exchange(now, 9, &news(IRDA, restored), true);
        let v = m.received_changed().expect("it broke off");
        assert_eq!(
            v.files.iter().map(|f| f.stage.clone()).collect::<Vec<_>>(),
            [Arriving::Here, Arriving::Broken]
        );
        assert_eq!((x.want, x.there, m.busy()), (links(&[]), links(&[IRDA]), false));
    }
}

/// A job given outside the flow (as the driver's test does): refused on a link the board lacks; on one it has, it wants
/// the cable, starts once the PC holds it, and a restore ends it, its start and end reported with its number.
#[test]
fn a_job_of_its_own_wants_its_link_and_its_steps_are_said() {
    let mut fbus_only = PcModule::new(&PcIdent {
        links: links(&[FBUS]),
        memory: false,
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
    assert_eq!(x.want, links(&[FBUS]), "{x:?}");
    assert!(x.out[0].is_empty(), "nothing sent before the PC holds the cable");
    assert!(m.busy());
    let mut lines = x.lines;
    let x = m.exchange(2 * MS, 200, &held_fbus(), true);
    assert!(!x.out[0].is_empty(), "its first request, once the PC holds the cable");
    lines.extend(x.lines);
    let restored = news(
        FBUS,
        Seen {
            held: true,
            replugged: true,
            ..Seen::default()
        },
    );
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

/// Work over the USB cable has it put in where it begins, once: one a person pulls out meanwhile stays out until the next.
#[cfg(feature = "wd2")]
#[test]
fn work_over_usb_puts_the_cable_in_once() {
    const USB: usize = 3;
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-51"),
        version: String::from("4.0421.4"),
        links: links(&[FBUS, USB]),
        memory: false,
    });
    let x = m.exchange(MS, 100, &idle(), true);
    assert!(!x.cable_in && x.cable_free && !m.busy(), "nothing to send");
    let _ = m.add(vec![ContentFile::new("NgPic.gif", synth::gif())]);
    let v = m.view();
    assert_eq!(v.items[0].routes[0].via, Via::Usb);
    let x = m.exchange(2 * MS, 200, &idle(), true);
    assert_eq!((x.cable_in, x.want), (true, links(&[USB])));
    for at in 3..9 {
        let x = m.exchange(at * MS, 100 * u64::from(at), &idle(), true);
        assert_eq!((x.cable_in, x.want), (false, links(&[USB])), "it waits for the phone");
        assert!(!x.cable_free, "its cable stays");
    }
    m.command(QueueCmd::CancelAll);
    // its job ends, and with the next slice the cable is free
    let x = m.exchange(9 * MS, 900, &idle(), true);
    assert!(!x.cable_in, "{x:?}");
    let x = m.exchange(10 * MS, 1000, &idle(), true);
    assert!(!x.cable_in && x.cable_free, "{x:?}");
    let _ = m.add(vec![ContentFile::new("Again.gif", synth::gif())]);
    let x = m.exchange(11 * MS, 1100, &idle(), true);
    assert!(x.cable_in && !x.cable_free, "{x:?}");
}

/// A cable that was in while the phone started is one it never notices: it goes out and in again, each few seconds, until the
/// phone is there or nothing looks for it any more.
#[cfg(feature = "wd2")]
#[test]
fn a_cable_the_phone_has_not_noticed_goes_out_and_in_again() {
    const USB: usize = 3;
    let mut m = PcModule::new(&PcIdent {
        product: String::from("RH-51"),
        version: String::from("4.0421.4"),
        links: links(&[FBUS, USB]),
        memory: false,
    });
    let _ = m.add(vec![ContentFile::new("NgPic.gif", synth::gif())]);
    let port = |connected: bool| {
        // the port's word on what is plugged into it (`ngfxe_usb::cable`)
        let bytes = vec![0x81, 1, 0, u8::from(connected)];
        news(
            USB,
            Seen {
                held: true,
                bytes,
                ..Seen::default()
            },
        )
    };
    let mut again = Vec::new();
    for ms in (0..7000).step_by(100) {
        let x = m.exchange(ms * MS, u64::from(ms), &port(false), true);
        if x.cable_again {
            again.push(ms);
        }
    }
    assert_eq!(again, [3000, 6000]);
    for ms in (7000..15_000).step_by(100) {
        let x = m.exchange(ms * MS, u64::from(ms), &port(true), true);
        assert!(!x.cable_again, "the phone is there: {ms}");
    }
    m.command(QueueCmd::CancelAll);
    // its job ends, and with the next slice the cable is free
    let x = m.exchange(20_000 * MS, 20_000, &idle(), true);
    assert!(!x.cable_again, "{x:?}");
    let x = m.exchange(20_001 * MS, 20_001, &idle(), true);
    assert!(!x.cable_again && x.cable_free, "{x:?}");
}
