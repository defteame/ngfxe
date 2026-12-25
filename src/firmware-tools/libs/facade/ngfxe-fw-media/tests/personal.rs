// SPDX-License-Identifier: MPL-2.0

//! A made Series 60 phone's contacts, from the database on its C: drive.

use ngfxe_fw_media::{Kept, Media, Refusal};
use ngfxe_media::personal::{Contact, Number, NumberKind};
use ngfxe_testkit::synth::lffs::Drive;
use ngfxe_testkit::synth::phone::PhoneSpec;
use ngfxe_testkit::synth::{series60, wd2};

/// The image of a phone whose drive has `files`.
fn phone(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut d = Drive::new(8);
    d.file_at("Nokia/Images/Rose.jpg", b"\xFF\xD8\xFF\xE0");
    for (path, data) in files {
        d.file_at(path, data);
    }
    d.list();
    wd2::phone(&wd2::core(7), &[], &d.bytes)
}

fn contacts(file: &[u8]) -> Result<Kept<Contact>, Refusal> {
    Media::open(&phone(&[("System/Data/Contacts.cdb", file)]))
        .unwrap()
        .contacts()
}

fn number(kind: NumberKind, number: &str) -> Number {
    Number {
        kind,
        number: number.to_owned(),
    }
}

const ANNA: series60::Fields<'_> = &[
    ("First name", "Anna"),
    ("Last name", "Berg"),
    ("Company", "Acme"),
    ("Job title", "Baker"),
    ("Mobile", "+3585550123"),
    ("Telephone", "5550124"),
    ("Tel. (home)", "5550125"),
    ("Fax (home)", "5550126"),
    ("E-mail", "anna@example.com"),
    ("Web address", "example.com/anna"),
    ("City (home)", "Salo"),
    ("Street (home)", "Rose 1"),
    ("Note", "Likes roses\u{2029}and \u{20AC}"),
    ("Ringing tone", "C:\\Nokia\\Sounds\\Digital\\Ann.amr"),
];

#[test]
fn a_contact_has_every_field_the_phone_shows() {
    let kept = contacts(&series60::contacts(&[ANNA, &[("Last name", "\u{417}\u{43E}\u{44F}")]])).unwrap();
    assert_eq!(kept.lost, 0);
    let anna = Contact {
        location: 1,
        name: "Anna Berg".to_owned(),
        numbers: vec![
            number(NumberKind::Mobile, "+3585550123"),
            number(NumberKind::General, "5550124"),
            number(NumberKind::Home, "5550125"),
            number(NumberKind::Fax, "5550126"),
        ],
        emails: vec!["anna@example.com".to_owned()],
        addresses: vec!["Rose 1, Salo".to_owned()],
        urls: vec!["example.com/anna".to_owned()],
        notes: vec![
            "Company: Acme".to_owned(),
            "Job title: Baker".to_owned(),
            "Likes roses\nand \u{20AC}".to_owned(),
            "Ringing tone: Ann.amr".to_owned(),
        ],
        ..Contact::default()
    };
    let zoya = Contact {
        location: 2,
        name: "\u{417}\u{43E}\u{44F}".to_owned(),
        ..Contact::default()
    };
    assert_eq!(kept.records, [anna, zoya]);
}

/// A number under a label of the person's own is of the kind it was, a field that is listed by its label has theirs, and a
/// birthday takes nothing else with it.
#[test]
fn a_contact_with_own_labels_and_a_birthday_is_whole() {
    let kept = contacts(&series60::contacts(&[&[
        ("First name", "Anna"),
        ("Tel. (home)=Boat", "5550123"),
        ("Birthday", ""),
        ("Job title=\u{420}\u{43E}\u{43B}\u{44C}", "Baker"),
        ("Note", "Likes roses"),
    ]]))
    .unwrap();
    assert_eq!((kept.records.len(), kept.lost), (1, 0));
    assert_eq!(kept.records[0].numbers, [number(NumberKind::Home, "5550123")]);
    assert_eq!(
        kept.records[0].notes,
        ["\u{420}\u{43E}\u{43B}\u{44C}: Baker", "Likes roses"]
    );
}

/// Four hundred contacts take the file past its first marks, in many clusters.
#[test]
fn every_contact_is_there() {
    let names: Vec<String> = (0..400).map(|n| format!("Name {n}")).collect();
    let fields: Vec<[(&str, &str); 1]> = names.iter().map(|n| [("First name", n.as_str())]).collect();
    let people: Vec<series60::Fields<'_>> = fields.iter().map(|f| &f[..]).collect();
    let kept = contacts(&series60::contacts(&people)).unwrap();
    assert_eq!(kept.lost, 0);
    assert!(kept.records.iter().map(|c| &c.name).eq(&names));
}

/// A byte of a contact's field changed: it is left out and counted, the others stay.
#[test]
fn a_contact_that_is_not_understood_is_counted() {
    let mut file = series60::contacts(&[ANNA, &[("Mobile", "5550177")], &[("Mobile", "5550188")]]);
    // the field's own kind, which no contact on the phones has
    let field = 0x07C0_0214u32.to_le_bytes();
    let at: Vec<usize> = (0..file.len() - 4).filter(|i| file[*i..*i + 4] == field).collect();
    assert_eq!(at.len(), 3);
    file[at[1] + 5] = 1;
    let kept = contacts(&file).unwrap();
    assert_eq!(kept.lost, 1);
    let left: Vec<u16> = kept.records.iter().map(|c| c.location).collect();
    assert_eq!(left, [1, 3]);
}

#[test]
fn a_list_that_does_not_read_is_no_empty_one() {
    assert_eq!(contacts(b"the phone's own"), Err(Refusal::NoList));
    // a phone that has not made it yet has none
    let image = phone(&[]);
    let m = Media::open(&image).unwrap();
    assert_eq!(m.contacts().unwrap().records, []);
    // nor does another kind of phone have it in a file
    let nokia = ngfxe_testkit::synth::phone::phone(&PhoneSpec::default());
    assert_eq!(Media::open(&nokia.die).unwrap().contacts(), Err(Refusal::NoList));
}
