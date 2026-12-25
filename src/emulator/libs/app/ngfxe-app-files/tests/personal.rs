// SPDX-License-Identifier: MPL-2.0

//! The lists of a person's in a made Series 60 phone's files, as the listing carries them.

use ngfxe_app_files::{Head, Reader};
use ngfxe_app_proto::protocol::{FilesState, PersonalKept, PersonalList, PersonalState};
use ngfxe_fw_media::is_series60;
use ngfxe_media::personal::NoSim;
use ngfxe_testkit::synth::lffs::Drive;
use ngfxe_testkit::synth::{phone, series60, wd2};

const CONTACTS: &str = "System/Data/Contacts.cdb";
const NOT_READ: &str = "This list can't be read from the phone's memory.";

/// The image of a phone whose contacts' file is `file`.
fn image(file: &[u8]) -> Vec<u8> {
    let mut d = Drive::new(8);
    d.file_at(CONTACTS, file);
    d.list();
    wd2::phone(&wd2::core(7), &[], &d.bytes)
}

fn whole(running: bool) -> Head {
    Head {
        whole: true,
        followed: true,
        running,
        ..Head::default()
    }
}

fn contacts(r: &Reader) -> PersonalKept {
    let lists = r.view().personal;
    lists
        .into_iter()
        .find(|k| k.row.list == PersonalList::Contacts)
        .unwrap()
}

fn names(r: &Reader) -> Vec<String> {
    let found = contacts(r).found.unwrap().found.contacts.unwrap();
    found.into_iter().map(|c| c.name).collect()
}

const ANNA: series60::Fields<'_> = &[("First name", "Anna"), ("Mobile", "5550123")];
const BOB: series60::Fields<'_> = &[("First name", "Bob"), ("Mobile", "5550177")];

#[test]
fn a_phone_s_contacts_come_with_its_files() {
    for running in [false, true] {
        let mut r = Reader::new("k");
        r.flash(whole(running), image(&series60::contacts(&[ANNA, BOB])));
        let kept = contacts(&r);
        assert_eq!(
            (kept.row.state, kept.row.done, kept.row.total),
            (PersonalState::Ready, 2, 2)
        );
        let found = kept.found.as_ref().unwrap();
        // what the SIM card keeps is not in the phone's memory, which is told
        assert_eq!((found.no_sim, found.lost), (Some(NoSim::Unread), 0));
        assert_eq!(names(&r), ["Anna", "Bob"]);
        assert!(!format!("{kept:?}").contains("Anna"), "no name in a log");
        // what it was is not another phone's
        r.dropped(FilesState::AfterRestart);
        assert!(r.view().personal.is_empty());
    }
}

#[test]
fn a_list_that_does_not_read_says_so_and_a_running_phone_s_stays() {
    let mut r = Reader::new("k");
    r.flash(whole(false), image(b"no database"));
    let kept = contacts(&r);
    assert_eq!(
        (kept.row.state, kept.row.why.as_deref()),
        (PersonalState::Failed, Some(NOT_READ))
    );
    assert!(kept.found.is_none() && r.view().state == FilesState::Ready);
    // the phone runs, and is writing the file as it is read
    r.flash(whole(true), image(&series60::contacts(&[ANNA])));
    r.flash(whole(true), image(b"half a database"));
    assert_eq!(names(&r), ["Anna"]);
    r.flash(whole(true), image(&series60::contacts(&[ANNA, BOB])));
    assert_eq!(names(&r), ["Anna", "Bob"]);
}

#[test]
fn its_calls_come_too_with_no_word_of_the_sim_card() {
    let mut d = Drive::new(8);
    let log = series60::calls(&[(1, "5550123", "Anna", 0), (3, "5550177", "", 9)]);
    d.file_at("System/Data/Logdbu.dat", &log);
    d.list();
    let mut r = Reader::new("k");
    r.flash(whole(true), wd2::phone(&wd2::core(7), &[], &d.bytes));
    let lists = r.view().personal;
    let calls = lists.iter().find(|k| k.row.list == PersonalList::Calls).unwrap();
    assert_eq!((calls.row.state, calls.row.total), (PersonalState::Ready, 2));
    let found = calls.found.as_ref().unwrap();
    assert_eq!((found.no_sim, found.lost), (None, 0));
    let numbers: Vec<&str> = found.found.calls.iter().flatten().map(|c| c.number.as_str()).collect();
    assert_eq!(numbers, ["5550177", "5550123"]);
    // a phone without the file of its contacts has none yet
    assert_eq!(contacts(&r).found.unwrap().found.contacts, Some(vec![]));
}

#[test]
fn its_texts_come_too_the_sim_card_s_told_apart() {
    let mail = |from, words, seconds| series60::Mail {
        folder: series60::INBOX,
        with: series60::With::From(from),
        words: Some(words),
        seconds,
        unread: false,
    };
    let mut d = Drive::new(8);
    for (path, file) in series60::mail(&[mail("5550123", "Hello", 0), mail("5550177", "There", 9)], 2) {
        d.file_at(&path, &file);
    }
    d.list();
    let mut r = Reader::new("k");
    r.flash(whole(false), wd2::phone(&wd2::core(7), &[], &d.bytes));
    let lists = r.view().personal;
    let texts = lists.iter().find(|k| k.row.list == PersonalList::Messages).unwrap();
    assert_eq!((texts.row.state, texts.row.total), (PersonalState::Ready, 2));
    let found = texts.found.as_ref().unwrap();
    assert_eq!((found.no_sim, found.lost), (Some(NoSim::Unread), 0));
    let words: Vec<&str> = found.found.messages.iter().flatten().map(|m| m.text.as_str()).collect();
    assert_eq!(words, ["There", "Hello"]);
    assert!(!format!("{texts:?}").contains("Hello"), "no words in a log");
}

#[test]
fn another_kind_of_phone_has_none_in_its_files() {
    let die = phone::phone(&phone::PhoneSpec::default()).die;
    assert!(!is_series60(&die));
    let mut r = Reader::new("k");
    r.flash(whole(false), die);
    assert!(r.view().state == FilesState::Ready && r.view().personal.is_empty());
}
