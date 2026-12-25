// SPDX-License-Identifier: MPL-2.0

//! The content harness (`ngfxe_content`): what a person drops onto the phone, read by every parser — the sniff, the ZIP
//! reader, the manifest and JAD grammar, the suite's check and the JAD it makes, the picture and MIDI headers, vCard
//! and vCalendar, the Phonet file system's answers — planned on each registered build, and installed with whatever the
//! phone answers. One entry per selector ([`crate::pick`]); the properties: nothing panics, a made JAD checks with its
//! JAR, a plan's files carry the phone's CRC of their bytes, a plan is the same twice, an install asks at most a job an
//! answer and ends.

use ngfxe_content::midlet::Suite;
use ngfxe_content::zip::{JAR, Zip};
use ngfxe_content::{Install, Item, JobOptions, Next, Options, gather, plan_all, sniff, versit};
use ngfxe_desc::content::Transport;
use ngfxe_media::header;
use ngfxe_media::manifest::{Attributes, Grammar};
use ngfxe_pc::fbus::files::Deleted;
use ngfxe_pc::fbus::seq::{Exchange, ScriptResult};
use ngfxe_pc::job::{Job, Outcome};
use ngfxe_phonet::fs as phonet;

use crate::{pick, split_nul};

/// The first registered build's caps (04.08's), through the catalogue's flat caps index.
fn first_caps() -> &'static ngfxe_desc::content::ContentCaps {
    ngfxe_catalogue::caps::all().next().expect("a build with caps")
}

/// The harness.
pub fn content(data: &[u8]) {
    let (sel, rest) = pick(data);
    match sel % 8 {
        0 => {
            let names = ["a.jar", "a.jad", "p.wbmp", "t.mid", "c.vcf", "x"];
            let _ = sniff(rest, names[usize::from(sel / 8) % names.len()]);
        }
        1 => {
            if let Ok(z) = Zip::read(rest, JAR) {
                for e in z.entries() {
                    let _ = z.read_entry(e);
                }
            }
        }
        2 => {
            let g = if sel & 8 == 0 { Grammar::Manifest } else { Grammar::Jad };
            if let Ok(a) = Attributes::parse(rest, g) {
                let jad = a.to_jad();
                if jad.len() <= ngfxe_media::manifest::MAX_TEXT {
                    let back = Attributes::parse(&jad, Grammar::Jad).expect("a JAD written from attributes reads back");
                    assert_eq!(back.len(), a.len());
                }
            }
        }
        3 => {
            let (jar, jad) = split_nul(rest);
            let jad = (!jad.is_empty()).then_some(jad);
            if let Ok(s) = Suite::check(jar, jad)
                && jad.is_none()
            {
                let made = s.jad_for("s.jar");
                if made.len() <= ngfxe_media::manifest::MAX_TEXT {
                    assert!(Suite::check(jar, Some(&made)).is_ok(), "a made JAD checks with its JAR");
                }
            }
        }
        4 => {
            let _ = header::picture(rest, "p.wbmp");
            let _ = header::midi(rest);
        }
        5 => {
            let _ = versit::vcard(rest);
            let _ = versit::vcalendar(rest);
            let _ = ngfxe_media::personal::vcard::read(rest);
        }
        6 => {
            // up to three items, NUL-separated, planned on every build
            let mut items = Vec::new();
            let mut at = rest;
            for name in ["x.jar", "x.jad", "y.gif"] {
                let (a, b) = split_nul(at);
                items.push(Item::new(name, a));
                if b.is_empty() {
                    break;
                }
                at = b;
            }
            let _ = gather(&items);
            for c in ngfxe_catalogue::caps::all() {
                let plans = plan_all(&items, c, &Options::default());
                for p in plans.iter().flatten() {
                    for f in &p.files {
                        assert_eq!(f.fs_crc, phonet::fs_crc16(&f.bytes));
                    }
                }
                assert_eq!(
                    plans,
                    plan_all(&items, c, &Options::default()),
                    "a plan is the same twice"
                );
            }
        }
        _ => {
            let _ = phonet::answer(rest);
            install_against(rest);
        }
    }
}

/// The tone the harness's install writes (selector 7): a MIDI file of one empty track.
pub const MIDI: &[u8] = b"MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xE0MTrk\x00\x00\x00\x04\x00\xFF/\x00";

/// [`MIDI`] installed over the cable on 04.08, the phone answering each file-system request with the next piece of
/// `data` (a length byte, then that many bytes; the pieces again from the start when they run out): whatever the
/// answers, the install asks for at most one job per answer taken and ends: its operations are three, and one that stops
/// half way deletes what it made, which the phone may do or not.
fn install_against(data: &[u8]) {
    let opts = Options {
        transports: &[Transport::Fbus],
        ..Options::default()
    };
    let Some(Ok(plan)) = plan_all(&[Item::new("t.mid", MIDI)], first_caps(), &opts)
        .into_iter()
        .next()
    else {
        panic!("a MIDI file is planned on 04.08");
    };
    let mut at = data;
    let mut piece = || -> Vec<u8> {
        if at.is_empty() {
            at = data;
        }
        let Some((&n, tail)) = at.split_first() else {
            return Vec::new();
        };
        let (p, rest) = tail.split_at(usize::from(n).min(tail.len()));
        at = rest;
        p.to_vec()
    };
    let mut inst = Install::new(plan, JobOptions::default());
    let mut next = inst.start();
    for _ in 0..4 {
        let done = match &next {
            Next::Run(Job::Script(s)) => Outcome::Script(ScriptResult {
                answers: s
                    .steps
                    .iter()
                    .map(|_| Exchange {
                        typ: String::from("6D"),
                        payload: piece(),
                        frames: 1,
                    })
                    .collect(),
            }),
            Next::Run(Job::FsDelete(_)) => Outcome::Deleted(Deleted { files: Vec::new() }),
            _ => break,
        };
        next = inst.next(&Ok(done));
    }
    assert!(
        inst.ended(),
        "an install of three operations ends within four jobs: {next:?}"
    );
}
