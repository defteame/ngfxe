// SPDX-License-Identifier: MPL-2.0

//! A phone's SIM card kept between its sessions: a contact the cable puts on the card and a text message the network
//! delivers to it are still there in the next session, started from the first one's die with the card's file beside it
//! (`start.nor`, `start.sim`), as the apps keep a phone. The second session's log, replayed by `ngfxe run --replay` with
//! the file beside the die, is the same machine in every section; without the file, the replay is refused by its name.
//!
//! Both sessions have the plain card (`--sim mini`), which a phone made by an earlier version of the apps was kept with.
//! The phone goes on with the full one (`--sim full`) both ways an app opens it: started from what the first session
//! left, and restored from the second one's snapshot. The contact and the texts are there, another text comes in, and
//! the started phone takes another contact.
//!
//! The texts are counted in the card's file on every phone. The 1100, the 2300 and the 1600 keep the card from a PC
//! ([`TO_ITSELF`]): their contact is the phone's own, in its die, and the texts are not asked for over the cable.
//!
//! One build a shipped model, each a firmware trial (`--ignored`); an absent die is a loud skip.

#![allow(clippy::print_stderr)]

use std::path::Path;
use std::time::Duration;

use ngfxe_emu_proto::api::Command;
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::DspChoice;
use ngfxe_emu_session::open::media::SIM;
use ngfxe_hostlink::virtual_pc::{Job, Outcome};
use ngfxe_pc::fbus::Memory;
use ngfxe_pc::fbus::decode::PhonebookEntry;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::say;
use ngfxe_tests::session::{Linked, Logged, in_process, replay_and_hold, steady};

const NAME: &str = "Ada Example";
const NUMBER: &str = "+15550123";
const FROM: &str = "+15550100";
const TEXTS: [&str; 3] = ["Kept on the card", "Came later", "Came last"];

/// The cards `--sim` names: the plain one, and the full one.
const PLAIN: &str = "mini";
const FULL: &str = "full";
/// The last place for a contact, on the card of every phone here.
const LAST: u16 = 10;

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
fn on_card(sim: &[u8]) -> [usize; 3] {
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
/// From a phone at rest to a text in [`full_card`]'s started session, on the phones of [`TO_ITSELF`].
const QUIET: u64 = 60_000_000;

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

/// A session on `die` with the card `card`, at rest, with the card's contents `sim` laid where given, restored from
/// `snapshot` where given.
fn open(test: &str, build: &str, die: &Path, card: &str, sim: Option<Vec<u8>>, snapshot: Option<&[u8]>) -> Linked {
    let mut d = Linked::open(test, die, |o, i| {
        if ngfxe_tests::builds()
            .get(build)
            .is_some_and(|b| b.recorded_on_own_code())
        {
            o.machine.dsp = DspChoice::Lle;
        }
        o.sim.spec = String::from(card);
        if let Some(bytes) = snapshot {
            o.snapshots.restore = Some(HostPath(String::from("before.snap")));
            i.restore = Some(Ok(bytes.to_vec()));
        }
        i.media.extend(sim.map(|b| (MediaSlot(String::from(SIM)), Ok(b))));
    });
    d.run_to(AT_REST);
    d
}

/// The first session: a contact and a text message put on the card, the die and the card's file written into `dir`.
fn first(test: &str, build: &str, die: &Path, dir: &Path) {
    let mut d = open(test, build, die, PLAIN, None, None);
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
        [1, 0, 0],
        "{test}: the texts on the card after the first session"
    );
    std::fs::write(dir.join("start.sim"), sim).expect("the card's file written");
}

/// The contacts the card (or the phone, [`TO_ITSELF`]) gives a PC at `first` to `last`.
fn contacts(d: &mut Linked, build: &str, first: u16, last: u16) -> Vec<PhonebookEntry> {
    let read = Job::ReadPhonebook {
        memory: memory(build),
        first,
        last,
    };
    match job(d, read) {
        Outcome::Phonebook(book) => book,
        other => panic!("{}: the card's contacts: {other:?}", d.test),
    }
}

/// The contact and the first `n` of [`TEXTS`] are on the card, and the phone gives them.
fn holds(d: &mut Linked, build: &str, n: usize) {
    let test = d.test.clone();
    let book = contacts(d, build, 1, 2);
    // a card's name field is filled with spaces
    assert_eq!(book[0].name.as_deref().map(str::trim_end), Some(NAME), "{test}");
    assert_eq!(book[0].numbers.as_deref(), Some(&[String::from(NUMBER)][..]), "{test}");
    assert_eq!(book[1].error.as_deref(), Some("empty"), "{test}");
    if !TO_ITSELF.contains(&build) {
        let Outcome::Sms(read) = job(d, Job::ReadSms) else {
            panic!("{test}: the Inbox");
        };
        let mut texts: Vec<&str> = read.messages.iter().filter_map(|m| m.text.as_deref()).collect();
        texts.sort_unstable();
        let mut want = TEXTS[..n].to_vec();
        want.sort_unstable();
        assert_eq!(texts, want, "{test}: {:?}", read.messages);
    }
    texts_there(d, n);
}

/// The first `n` of [`TEXTS`] are in the card's contents.
fn texts_there(d: &Linked, n: usize) {
    let sim = d.s.sim_card().unwrap_or_else(|| panic!("{}: no card", d.test));
    let want: [usize; 3] = core::array::from_fn(|k| usize::from(k < n));
    assert_eq!(on_card(&sim), want, "{}: the texts on the card", d.test);
}

/// The phone kept with the plain card, given the full one: started from what the first session left, and restored from
/// `plain`, the second session's end.
///
/// A [`TO_ITSELF`] phone is asked over the cable only once, at the end of the started session. With either card, the
/// 1600 restarts by itself at some moments near a PC's question, and a text message that comes in then is late or lost:
/// here the text comes [`QUIET`] steps after the phone is at rest, where none of 32 runs met a restart. A restored one
/// gives the PC its last answer from before the snapshot, and each of the three can restart after that \[C:run\].
fn full_card(test: &str, build: &str, dir: &Path, plain: &Logged) {
    let die = dir.join("start.nor");
    let sim = std::fs::read(dir.join("start.sim")).expect("the card's file");
    let to_itself = TO_ITSELF.contains(&build);

    let started = format!("{test}: started with the full card");
    let mut d = open(&started, build, &die, FULL, Some(sim.clone()), None);
    if to_itself {
        texts_there(&d, 1);
        let to = d.s.steps() + QUIET;
        d.run_to(to);
    } else {
        holds(&mut d, build, 1);
    }
    text_in(&mut d, TEXTS[1]);
    if !to_itself {
        let w = job(
            &mut d,
            Job::WritePhonebook {
                memory: Memory::Sim,
                location: LAST,
                name: String::from(NAME),
                number: String::from(NUMBER),
            },
        );
        assert!(
            matches!(&w, Outcome::PhonebookWrite(w) if w.ok),
            "{test}: a contact at {LAST} of the full card: {w:?}"
        );
        let there = contacts(&mut d, build, LAST, LAST);
        assert_eq!(
            there[0].name.as_deref().map(str::trim_end),
            Some(NAME),
            "{test}: at {LAST}"
        );
    }
    holds(&mut d, build, 2);
    steady(&d.s).unwrap_or_else(|e| panic!("{started}: {e:?}"));
    d.s.end();

    let restored = format!("{test}: restored with the full card");
    let mut d = open(&restored, build, &die, FULL, Some(sim), Some(&plain.end));
    assert_eq!(d.s.steps(), plain.end_at, "{restored}");
    if to_itself {
        texts_there(&d, 2);
    } else {
        holds(&mut d, build, 2);
    }
    text_in(&mut d, TEXTS[2]);
    if to_itself {
        texts_there(&d, 3);
    } else {
        holds(&mut d, build, 3);
    }
    steady(&d.s).unwrap_or_else(|e| panic!("{restored}: {e:?}"));
    d.s.end();
    say(&format!(
        "{test}: kept with the plain card, started and restored with the full one: all there"
    ));
}

/// The second session, from what the first left: the contact and the message are there, another message arrives.
fn second(test: &str, build: &str, dir: &Path) -> Logged {
    let sim = std::fs::read(dir.join("start.sim")).expect("the card's file");
    let mut d = open(test, build, &dir.join("start.nor"), PLAIN, Some(sim), None);
    text_in(&mut d, TEXTS[1]);
    holds(&mut d, build, 2);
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
    full_card(&test, build, dir, &logged);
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
    the_sim_is_kept_on_rm30_v0352 => "rm30-v0352";
    the_sim_is_kept_on_rh19_v0631 => "rh19-v0631";
    the_sim_is_kept_on_nhm7_v0620 => "nhm7-v0620";
    the_sim_is_kept_on_rh18_v0811 => "rh18-v0811";
    the_sim_is_kept_on_rh64_v0702 => "rh64-v0702";
    the_sim_is_kept_on_rm4_v0811 => "rm4-v0811";
}
