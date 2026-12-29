// SPDX-License-Identifier: MPL-2.0

//! The operator's multimedia messages as the apps report them: what *Incoming multimedia message…* sends and answers,
//! what a message the phone sent becomes (shown, and kept in the phone's folder), and a file's bound on the page's
//! protocol, which carries it as a `data:` URL ([`crate::data_url`]). A page shows the core's text as given.
//!
//! The emulated operator's MMSC keeps the message and notifies the phone by short message; the phone fetches it over
//! GPRS as a real one does (the five phones measured do, at once \[C:run\]). It needs the operator network with GPRS
//! and the operator's internet; when they are off the answer says where to turn them on in the app's words (its
//! Configuration).

use ngfxe_emu_proto::payload::MmsPart;
use ngfxe_media::kind::Class;
use ngfxe_media::{Hint, sniff};

use crate::command::Notice;

/// Who a message the person sends the phone is from, unless they say: a number reserved for fiction (NANP 555-01xx).
pub const DEFAULT_FROM: &str = "+15551234";

/// A picture's octets at most: the MMSC's bound for a message less room for its text (`ngfxe-ipnet`'s
/// `mms::MESSAGE_MAX`, which this layer does not reach; `tests/tests/operator_bounds.rs` holds it within). The MMSC
/// fits a picture to the phone (160 × 120, 30 KB) whatever its size within this. The page's protocol holds a picture to
/// it before decoding, to within a group of four letters ([`crate::data_url::decode`]). A message's files hold to it all
/// together, as the MMSC counts them before it fits a picture; sounds and videos go to the phone as they are, and each
/// phone takes what its own software says.
pub const PICTURE_MAX: usize = 290 * 1024;

/// The folder of the messages the phone sent, under the phone's own: `mms/<time>-<number>/<part>`.
pub const SENT_DIR: &str = "mms";

/// The answer when the phone's network has no MMSC (a multimedia message needs the operator network with GPRS; the
/// option takes effect at restart).
pub const NO_MMSC: &str = "Nothing was sent: turn on Emulate operator network (Configuration › Network and \
                           internet), then restart the phone.";

/// What the network and the phone are when a message is sent them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Asked {
    /// Its options have a GPRS cell with the operator's internet: the MMSC is there.
    pub mmsc: bool,
    /// The phone is registered with the network now.
    pub registered: bool,
    /// What is sent for its programs now waits on the network until they are up.
    pub programs_wait: bool,
}

/// Whether a message goes to the MMSC, and what the command answers.
#[must_use]
pub fn message_in(a: &Asked, from: &str) -> (bool, Notice) {
    if !a.mmsc {
        return (false, Notice::error(NO_MMSC));
    }
    let when = match (a.registered, a.programs_wait) {
        (false, _) => " once the phone is on the network",
        (true, true) => crate::sms::HELD,
        (true, false) => "",
    };
    // the MMSC notifies the phone, which fetches the message over GPRS with the operator's multimedia settings
    (
        true,
        Notice::info(format!(
            "Multimedia message from {from} on its way{when}. The phone needs the operator's multimedia settings: Send \
             multimedia settings."
        )),
    )
}

/// What a message the phone sent becomes: the answer that names its recipients.
#[must_use]
pub fn sent_notice(id: u32, to: &[String]) -> Notice {
    let to = if to.is_empty() {
        String::from("nobody")
    } else {
        to.join(", ")
    };
    Notice::info(format!("Multimedia message {id} sent to {to}"))
}

/// What every phone with multimedia messages has room for: 30 KB, the smallest class of the MMS conformance document
/// (OMA-MMS-CONF 1.2, *Image Basic*). A message within it that a phone rejects was not too large.
const EVERY_PHONE_TAKES: u32 = 30 * 1024;

/// What a message the phone would not take becomes. The phone says that it rejected it, not why: its size is a guess,
/// made only for a message larger than every phone takes. In thousands of octets, as the apps write a file's size, so it
/// is never less than the size the window gave the file in it.
#[must_use]
pub fn refused_notice(octets: u32, unknown: bool) -> Notice {
    let size = octets.div_ceil(1000);
    let guess = if octets > EVERY_PHONE_TAKES && !unknown {
        " It may be too large for this phone."
    } else {
        ""
    };
    Notice::error(format!("The phone refused the multimedia message ({size} KB).{guess}"))
}

/// A sound or a video as a message's part, its media type by its octets.
///
/// # Errors
///
/// It is neither: its octets back.
pub fn clip(name: &str, data: Vec<u8>) -> Result<MmsPart, Vec<u8>> {
    let kind = sniff(&data, Hint::name(name)).kind;
    if !matches!(kind.class(), Class::Sound | Class::Video) {
        return Err(data);
    }
    Ok(MmsPart {
        content_type: String::from(kind.mime()),
        name: String::from(name),
        data,
    })
}

/// Whether a message's files are within [`PICTURE_MAX`], or why not.
///
/// # Errors
///
/// They are larger together.
pub fn files_fit(files: &[MmsPart]) -> Result<(), String> {
    let octets: usize = files.iter().map(|p| p.data.len()).sum();
    if octets > PICTURE_MAX {
        return Err(format!(
            "A multimedia message takes files of {} KB at most, and these are {} KB",
            PICTURE_MAX / 1024,
            octets.div_ceil(1024)
        ));
    }
    Ok(())
}

/// A message's parts as the person gives them: its files (a picture, sounds, videos), then the text as a
/// `text/plain; charset=utf-8` part named `text.txt`, where there is one; none for neither.
#[must_use]
pub fn parts(text: &str, files: Vec<MmsPart>) -> Vec<MmsPart> {
    let mut parts = files;
    if !text.is_empty() {
        parts.push(MmsPart {
            content_type: String::from("text/plain; charset=utf-8"),
            name: String::from("text.txt"),
            data: text.as_bytes().to_vec(),
        });
    }
    parts
}

/// The file names a message's parts are kept under, in order: each part's name made safe for a folder (`part_file`)
/// and numbered again (`3-photo.jpg`) when an earlier part took that name.
#[must_use]
pub fn part_names(parts: &[MmsPart]) -> Vec<String> {
    let mut names: Vec<String> = Vec::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        let mut name = part_file(&p.name, i);
        if names.contains(&name) {
            name = format!("{}-{name}", i + 1);
        }
        names.push(name);
    }
    names
}

/// A part's name as a safe file name: its last path segment, keeping letters, digits, `.`, `-` and `_`; a part with
/// none, or one that would be hidden, is numbered (`part2`).
fn part_file(name: &str, index: usize) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    let safe: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe.is_empty() || safe.starts_with('.') {
        format!("part{}", index + 1)
    } else {
        safe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answers_say_what_is_true() {
        let (send, n) = message_in(
            &Asked {
                mmsc: false,
                registered: true,
                programs_wait: false,
            },
            DEFAULT_FROM,
        );
        assert!(!send && n.error && n.text == NO_MMSC);
        assert!(n.text.contains("Configuration") && n.text.contains("restart the phone") && !n.text.contains("--net"));
        let (send, n) = message_in(
            &Asked {
                mmsc: true,
                registered: false,
                programs_wait: true,
            },
            DEFAULT_FROM,
        );
        assert!(send && !n.error);
        assert_eq!(
            n.text,
            "Multimedia message from +15551234 on its way once the phone is on the network. The phone needs the \
             operator's multimedia settings: Send multimedia settings."
        );
        let (_, n) = message_in(
            &Asked {
                mmsc: true,
                registered: true,
                programs_wait: true,
            },
            DEFAULT_FROM,
        );
        assert!(
            n.text.starts_with(
                "Multimedia message from +15551234 on its way (held until the phone's programs are up). The"
            ),
            "{}",
            n.text
        );
        let s = sent_notice(3, &[String::from("5550100")]);
        assert_eq!(s.text, "Multimedia message 3 sent to 5550100");
        assert_eq!(sent_notice(4, &[]).text, "Multimedia message 4 sent to nobody");
    }

    #[test]
    fn a_refused_message_has_its_size_and_a_guess_only_where_it_can_be_the_size() {
        let n = refused_notice(169_956, false);
        assert!(n.error);
        assert_eq!(
            n.text,
            "The phone refused the multimedia message (170 KB). It may be too large for this phone."
        );
        assert_eq!(
            refused_notice(2000, false).text,
            "The phone refused the multimedia message (2 KB)."
        );
        assert_eq!(
            refused_notice(169_956, true).text,
            "The phone refused the multimedia message (170 KB)."
        );
    }

    #[test]
    fn a_parts_name_is_a_file_name() {
        assert_eq!(part_file("Sky.jpg", 0), "Sky.jpg");
        assert_eq!(part_file("../../etc/x y.txt", 1), "x_y.txt");
        assert_eq!(part_file("", 2), "part3");
        assert_eq!(part_file(".hidden", 0), "part1");
    }

    #[test]
    fn a_messages_parts_are_its_files_then_the_text() {
        let picture = MmsPart {
            content_type: String::from("image/jpeg"),
            name: String::from("Sky.jpg"),
            data: vec![0xFF, 0xD8],
        };
        let p = parts("Hi", vec![picture.clone()]);
        assert_eq!(p.len(), 2);
        assert_eq!(
            (p[0].content_type.as_str(), p[0].name.as_str(), p[0].data.as_slice()),
            ("image/jpeg", "Sky.jpg", &[0xFF, 0xD8][..])
        );
        assert_eq!(
            (p[1].content_type.as_str(), p[1].name.as_str(), p[1].data.as_slice()),
            ("text/plain; charset=utf-8", "text.txt", &b"Hi"[..])
        );
        assert_eq!(parts("", vec![picture]).len(), 1, "no text, no text part");
        assert_eq!(parts("Hi", Vec::new()).len(), 1);
        assert!(parts("", Vec::new()).is_empty());
    }

    #[test]
    fn a_sound_and_a_video_are_told_by_their_octets() {
        let voice = clip("note", b"#!AMR\n\x3c".to_vec()).unwrap();
        assert_eq!(
            (voice.content_type.as_str(), voice.name.as_str()),
            ("audio/amr", "note")
        );
        let video = clip("clip.amr", b"\0\0\0\x0cftyp3gp4".to_vec()).unwrap();
        assert_eq!(video.content_type, "video/3gpp", "whatever it is called");
        assert_eq!(
            clip("a.amr", vec![0xFF, 0xD8, 0xFF, 0xE0]),
            Err(vec![0xFF, 0xD8, 0xFF, 0xE0])
        );
        let of = |n: usize| MmsPart {
            data: vec![0; n],
            ..MmsPart::default()
        };
        assert_eq!(files_fit(&[of(PICTURE_MAX - 1), of(1)]), Ok(()));
        assert_eq!(
            files_fit(&[of(PICTURE_MAX), of(1)]).unwrap_err(),
            "A multimedia message takes files of 290 KB at most, and these are 291 KB"
        );
    }

    #[test]
    fn a_messages_parts_are_kept_under_names_of_their_own() {
        let part = |name: &str| MmsPart {
            name: String::from(name),
            ..MmsPart::default()
        };
        let names = part_names(&[part("a/Sky.jpg"), part("b/Sky.jpg"), part(""), part("text.txt")]);
        assert_eq!(names, ["Sky.jpg", "2-Sky.jpg", "part3", "text.txt"]);
    }
}
