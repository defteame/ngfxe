// SPDX-License-Identifier: MPL-2.0

//! The operator's mail as the apps and the command line give and report it: a mail's parts from a text and the files
//! attached to it and back, a file's media type, the files' bound, the phone's mailbox, and what *Incoming e-mail…*
//! answers. The emulated operator's mail service (`ngfxe-ipnet`'s `mail`) keeps the mail in the phone's mailbox until
//! the phone's own mail program fetches it.

use ngfxe_emu_proto::payload::MmsPart;
use ngfxe_media::kind::{Hint, Kind, sniff};

use crate::command::Notice;

/// Who a mail the person sends the phone is from, unless they say: a name in the domain reserved for examples
/// (RFC 2606, 3).
pub const DEFAULT_FROM: &str = "friend@example.com";

/// The phone's own address at the operator's mail service (`ngfxe-ipnet`'s `mail::MAILBOX`; held equal by
/// `tests/tests/operator_bounds.rs`, as the next two are).
pub const ADDRESS: &str = "phone@operator";
/// The server a phone's mail program sends by and fetches from (`mail::HOST`), each on its protocol's own port.
pub const SERVER: &str = "mail.operator";
/// The mailbox's user name, and a password it takes (`mail::LOGIN`).
pub const USER: &str = "phone";

/// The folder of the mails the phone sent, under the phone's own: `mail/<time>-<number>/<part>`.
pub const SENT_DIR: &str = "mail";

/// The file a sent mail's text is kept as, beside its attachments.
pub const TEXT_FILE: &str = "text.txt";

/// The answer when the phone's network has no mail service (the option takes effect at restart).
pub const NO_SERVICE: &str = "Nothing was sent: turn on Emulate operator network (Configuration › Network and \
                              internet), then restart the phone.";

/// The end of the answer to e-mail settings sent to a phone whose e-mail program needs something at its first opening:
/// the app's *Quick guide* has the steps (its `model/guide/quickGuide.ts`), and the guide (docs/guide/running-ngfxe.md,
/// *Calls and messages*).
pub(crate) const FIRST_OPENING: &str =
    "The first time, E-mail says \"Invalid file\": the steps are in the Quick guide.";

/// Whether a mail goes to the phone's mailbox, and what the command answers: `service`, the phone's network has the
/// mail service; `first`, what a person has to know at the first opening of its e-mail program, where its description
/// has it (`ngfxe-desc`'s `NetProgram::first_opening`): said in place of the sender and of when it comes, as a notice
/// covers the phone's keys on a narrow page.
#[must_use]
pub fn mail_in(service: bool, first: Option<&str>, from: &str) -> (bool, Notice) {
    if !service {
        return (false, Notice::error(NO_SERVICE));
    }
    let answer = match first {
        Some(first) => format!("The e-mail is in the phone's mailbox. {first}"),
        None => {
            format!("E-mail from {from} is in the phone's mailbox. The phone shows it when it next fetches its e-mail.")
        }
    };
    (true, Notice::info(answer))
}

/// What a mail the phone sent becomes: the answer that names its recipients.
#[must_use]
pub fn sent_notice(id: u32, to: &[String]) -> Notice {
    let to = if to.is_empty() {
        String::from("nobody")
    } else {
        to.join(", ")
    };
    Notice::info(format!("E-mail {id} sent to {to}"))
}

/// A mail's attached files' octets at most, together: the service's bound for a message (`ngfxe-ipnet`'s
/// `mail::MESSAGE_MAX`, which this layer does not reach; `tests/tests/operator_bounds.rs` holds it within) less what
/// base64 adds and room for the header and the text.
pub const FILES_MAX: usize = 360 * 1024;

/// A file's media type by its name's extension: a phone of the time knows a card and a calendar entry by the types
/// they had then (`text/x-vcard`, `text/x-vcalendar`), and a page stays a page.
#[must_use]
pub fn media_type(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    match Kind::of_extension(ext) {
        Some(Kind::VCard) => "text/x-vcard",
        Some(Kind::VCalendar) => "text/x-vcalendar",
        Some(Kind::Html) => "text/html",
        Some(k) => k.mime(),
        None => Kind::Unknown.mime(),
    }
}

/// The media type a file of a sent mail is shown by: the phone's own word, and what the octets are where the phone says
/// only that they are octets.
#[must_use]
pub fn sent_type(part: &MmsPart) -> String {
    let said = part.content_type.to_ascii_lowercase();
    let media = said.split(';').next().unwrap_or("").trim();
    if !media.is_empty() && media != Kind::Unknown.mime() {
        return said;
    }
    String::from(sniff(&part.data, Hint::name(&part.name)).kind.mime())
}

/// A mail's parts as the person gives them: the text as a `text/plain; charset=utf-8` part without a name, where there
/// is one, then each file (name, octets) attached under its name.
#[must_use]
pub fn parts(text: &str, files: Vec<(String, Vec<u8>)>) -> Vec<MmsPart> {
    let mut parts = Vec::new();
    if !text.is_empty() {
        parts.push(MmsPart {
            content_type: String::from("text/plain; charset=utf-8"),
            name: String::new(),
            data: text.as_bytes().to_vec(),
        });
    }
    parts.extend(files.into_iter().map(|(name, data)| MmsPart {
        content_type: String::from(media_type(&name)),
        name,
        data,
    }));
    parts
}

/// A mail's text and its attached files, apart: the text of its `text/plain` parts without a name of their own, one
/// after the other, and every other part.
#[must_use]
pub fn split(parts: Vec<MmsPart>) -> (String, Vec<MmsPart>) {
    let mut text = String::new();
    let mut files = Vec::new();
    for p in parts {
        let media = p.content_type.split(';').next().unwrap_or("").trim();
        if p.name.is_empty() && (media.is_empty() || media.eq_ignore_ascii_case("text/plain")) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&String::from_utf8_lossy(&p.data).replace("\r\n", "\n"));
        } else {
            files.push(p);
        }
    }
    (String::from(text.trim_end_matches('\n')), files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sent_mails_text_is_no_file() {
        let sent = |parts: Vec<MmsPart>| {
            let (text, files) = split(parts);
            (text, files.into_iter().map(|p| p.name).collect::<Vec<_>>())
        };
        let mut all = parts("At one.\r\n", vec![(String::from("Sky.jpg"), vec![0xFF, 0xD8])]);
        all.push(MmsPart {
            content_type: String::from("text/plain"),
            name: String::from("list.txt"),
            data: b"eggs".to_vec(),
        });
        assert_eq!(
            sent(all),
            (
                String::from("At one."),
                vec![String::from("Sky.jpg"), String::from("list.txt")]
            )
        );
        let mut two = parts("One", Vec::new());
        two.extend(parts("Two", Vec::new()));
        assert_eq!(sent(two).0, "One\nTwo");
        assert_eq!(sent(Vec::new()), (String::new(), Vec::new()));
    }

    #[test]
    fn the_answers_say_what_is_true() {
        let (send, n) = mail_in(false, Some("Look."), DEFAULT_FROM);
        assert!(!send && n.error && n.text == NO_SERVICE);
        let (send, n) = mail_in(true, None, DEFAULT_FROM);
        assert!(send && !n.error && n.text.contains(DEFAULT_FROM), "{}", n.text);
        // a program with something to know at its first opening: that is said
        assert_eq!(
            mail_in(true, Some("Look."), DEFAULT_FROM).1.text,
            "The e-mail is in the phone's mailbox. Look."
        );
        assert_eq!(
            sent_notice(2, &[String::from("friend@example.com")]).text,
            "E-mail 2 sent to friend@example.com"
        );
    }

    #[test]
    fn a_mails_parts_are_the_text_then_the_files() {
        let p = parts(
            "Hi",
            vec![
                (String::from("Sky.JPG"), vec![0xFF, 0xD8]),
                (String::from("Iris.vcf"), b"BEGIN:VCARD".to_vec()),
            ],
        );
        let of: Vec<_> = p.iter().map(|p| (p.content_type.as_str(), p.name.as_str())).collect();
        assert_eq!(
            of,
            [
                ("text/plain; charset=utf-8", ""),
                ("image/jpeg", "Sky.JPG"),
                ("text/x-vcard", "Iris.vcf")
            ]
        );
        assert!(parts("", Vec::new()).is_empty());
    }

    #[test]
    fn a_sent_file_said_to_be_octets_is_shown_as_what_it_is() {
        let shown = |content_type: &str, name: &str, data: &[u8]| {
            sent_type(&MmsPart {
                content_type: String::from(content_type),
                name: String::from(name),
                data: data.to_vec(),
            })
        };
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0, 16, b'J', b'F', b'I', b'F', 0];
        assert_eq!(shown("application/octet-stream", "test.jpg", &jpeg), "image/jpeg");
        assert_eq!(shown("", "test", &jpeg), "image/jpeg");
        assert_eq!(shown("Image/GIF", "test.jpg", &jpeg), "image/gif", "the phone's word");
        assert_eq!(
            shown("application/octet-stream", "notes", &[1, 2, 3]),
            "application/octet-stream"
        );
    }

    #[test]
    fn a_file_without_a_known_name_is_octets() {
        assert_eq!(media_type("notes"), "application/octet-stream");
        assert_eq!(media_type("page.html"), "text/html");
        assert_eq!(media_type("day.vcs"), "text/x-vcalendar");
    }
}
