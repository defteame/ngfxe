// SPDX-License-Identifier: MPL-2.0

//! A phone's SIM card kept between its sessions: a contact the cable puts on the card and a text message the network
//! delivers to it are still there in the next session, started from the first one's die with the card's file beside it
//! (`start.nor`, `start.sim`), as the apps keep a phone. The second session's log, replayed by `ngfxe run --replay` with
//! the file beside the die, is the same machine in every section; without the file, the replay is refused by its name.
//!
//! The texts are counted in the card's file on every phone. The 1100, the 2300 and the 1600 keep the card from a PC
//! ([`TO_ITSELF`]): their contact is the phone's own, in its die, and the texts are not asked for over the cable.
//!
//! One build a shipped model, each a firmware trial (`--ignored`); an absent die is a loud skip.

#![allow(clippy::print_stderr)]

use std::path::Path;
use std::time::Duration;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::MediaSlot;
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::open::media::SIM;
use ngfxe_hostlink::virtual_pc::{Job, Outcome};
use ngfxe_pc::fbus::Memory;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{Linked, Logged, in_process, replay_and_hold};

const NAME: &str = "Ada Example";
const NUMBER: &str = "+15550123";
const FROM: &str = "+15550100";
const TEXTS: [&str; 2] = ["Kept on the card", "Came later"];

/// The builds that refuse a PC the SIM card's contacts, to write (cause 0x29) and to read (0x3D), and give it no texts
/// \[C:run\].
const TO_ITSELF: &[&str] = &["rh18-v0811", "rh64-v0702", "rm4-v0811"];

/// Where the contact goes on `build`.
fn memory(build: &str) -> Memory {
    if TO_ITSELF.contains(&build) {
        Memory::Phone
    } else {
        Memory::Sim
    }
}

/// How often each of [`TEXTS`] is in the card's contents, where a message's characters lie packed, seven bits each.
fn on_card(sim: &[u8]) -> [usize; 2] {
    TEXTS.map(|text| {
        let (mut packed, mut bits, mut held) = (Vec::new(), 0u32, 0);
        for b in text.bytes() {
            bits |= u32::from(b) << held;
            held += 7;
            if held >= 8 {
                packed.push(bits as u8);
                bits >>= 8;
                held -= 8;
            }
        }
        // the last few bits share their byte with what comes after
        sim.windows(packed.len()).filter(|w| *w == packed).count()
    })
}

/// Steps to a phone at rest on every build, and from a text sent to it to its being taken in.
const AT_REST: u64 = 600_000_000;
const DELIVERED: u64 = 150_000_000;

/// The job's answer, within a minute of guest time.
fn job(d: &mut Linked, job: Job) -> Outcome {
    let what = job.what();
    let (_, r) = d.job(job, Duration::from_secs(60));
    r.unwrap_or_else(|e| panic!("{}: {what}: {e}", d.test))
}

/// `text` from [`FROM`], taken in.
fn text_in(d: &mut Linked, text: &str) {
    d.command(Command::SmsIn {
        from: String::from(FROM),
        text: String::from(text),
    });
    let to = d.s.steps() + DELIVERED;
    d.run_to(to);
}

/// A session on `die`, at rest, with the card's contents `sim` laid where given.
fn open(test: &str, build: &str, die: &Path, sim: Option<Vec<u8>>) -> Linked {
    let mut d = Linked::open(test, die, |o, i| {
        if ngfxe_tests::builds()
            .get(build)
            .is_some_and(|b| b.recorded_on_own_code())
        {
            o.machine.dsp = DspChoice::Lle;
        }
        i.media.extend(sim.map(|b| (MediaSlot(String::from(SIM)), Ok(b))));
    });
    d.run_to(AT_REST);
    d
}

/// The first session: a contact and a text message put on the card, the die and the card's file written into `dir`.
fn first(test: &str, build: &str, die: &Path, dir: &Path) {
    let mut d = open(test, build, die, None);
    text_in(&mut d, TEXTS[0]);
    let w = job(
        &mut d,
        Job::WritePhonebook {
            memory: memory(build),
            location: 1,
            name: String::from(NAME),
            number: String::from(NUMBER),
        },
    );
    assert!(matches!(&w, Outcome::PhonebookWrite(w) if w.ok), "{test}: {w:?}");
    let to = d.s.steps() + DELIVERED;
    d.run_to(to);
    let end = d.finish();
    let die = ngfxe_emu_session::surface::read_whole(&*end.media[0].1).expect("the die");
    std::fs::write(dir.join("start.nor"), &*die).expect("the die written");
    let sim = end.sim.unwrap_or_else(|| panic!("{test}: nothing was put on the card"));
    assert_eq!(
        on_card(&sim),
        [1, 0],
        "{test}: the texts on the card after the first session"
    );
    std::fs::write(dir.join("start.sim"), sim).expect("the card's file written");
}

/// The second session, from what the first left: the contact and the message are there, another message arrives.
fn second(test: &str, build: &str, dir: &Path) -> Logged {
    let sim = std::fs::read(dir.join("start.sim")).expect("the card's file");
    let mut d = open(test, build, &dir.join("start.nor"), Some(sim));
    text_in(&mut d, TEXTS[1]);
    let Outcome::Phonebook(book) = job(
        &mut d,
        Job::ReadPhonebook {
            memory: memory(build),
            first: 1,
            last: 2,
        },
    ) else {
        panic!("{test}: the card's contacts");
    };
    // a card's name field is filled with spaces
    assert_eq!(book[0].name.as_deref().map(str::trim_end), Some(NAME), "{test}");
    assert_eq!(book[0].numbers.as_deref(), Some(&[String::from(NUMBER)][..]), "{test}");
    assert_eq!(book[1].error.as_deref(), Some("empty"), "{test}");
    if !TO_ITSELF.contains(&build) {
        let Outcome::Sms(read) = job(&mut d, Job::ReadSms) else {
            panic!("{test}: the Inbox");
        };
        let mut texts: Vec<&str> = read.messages.iter().filter_map(|m| m.text.as_deref()).collect();
        texts.sort_unstable();
        assert_eq!(texts, [TEXTS[1], TEXTS[0]], "{test}: {:?}", read.messages);
    }
    let sim = d.s.sim_card().unwrap_or_else(|| panic!("{test}: no card"));
    assert_eq!(
        on_card(&sim),
        [1, 1],
        "{test}: the texts on the card after the second session"
    );
    d.command(Command::SaveSnapshot);
    let (end_at, end) = d.saves.last().cloned().expect("the end snapshot");
    d.s.end();
    d.drain();
    std::fs::write(dir.join("session.ngrl"), &d.log).expect("the log written");
    Logged {
        records: std::mem::take(&mut d.records),
        end_at,
        end,
    }
}

fn trial(build: &str) {
    let test = format!("sim_kept::{build}");
    let Some(die) = ngfxe_tests::selected_die_or_skip(&test, build) else {
        return;
    };
    let scratch = TempDir::new(&format!("sim-kept-{build}")).unwrap_or_else(|e| panic!("{test}: {e}"));
    let dir = scratch.path();
    first(&test, build, &die, dir);
    let logged = second(&test, build, dir);
    let start = dir.join("start.nor");
    replay_and_hold(&test, &start, dir, &logged);
    // without the card's file the logged session cannot be had again
    std::fs::remove_file(dir.join("start.sim")).expect("the card's file removed");
    let (code, _, err) = in_process(&[
        "run",
        "--flash",
        &start.display().to_string(),
        "--replay",
        &dir.join("session.ngrl").display().to_string(),
    ]);
    assert!(
        code != 0 && err.contains("the logged session had the medium sim beside its image and this one has none"),
        "{test}: {code}: {err}"
    );
    say(&format!("{test}: PASS"));
}

macro_rules! trials {
    ($($t:ident => $build:literal;)*) => {
        $(
            #[doc = concat!("The SIM card kept on the ", $build, " die.")]
            #[test]
            #[ignore = "a firmware trial: the default tier's SIM step (cargo xtask validate --tier default)"]
            fn $t() {
                trial($build);
            }
        )*
    };
}

trials! {
    the_sim_is_kept_on_rh20_0634 => "rh20-0634";
    the_sim_is_kept_on_rm37_0440 => "rm37-0440";
    the_sim_is_kept_on_nhl4jx_v0541 => "nhl4jx-v0541";
    the_sim_is_kept_on_rh37_v0622 => "rh37-v0622";
    the_sim_is_kept_on_npl5_v0317 => "npl5-v0317";
    the_sim_is_kept_on_rm30_v0522 => "rm30-v0522";
    the_sim_is_kept_on_rh19_v0631 => "rh19-v0631";
    the_sim_is_kept_on_nhm7_v0620 => "nhm7-v0620";
    the_sim_is_kept_on_rh18_v0811 => "rh18-v0811";
    the_sim_is_kept_on_rh64_v0702 => "rh64-v0702";
    the_sim_is_kept_on_rm4_v0811 => "rm4-v0811";
}
