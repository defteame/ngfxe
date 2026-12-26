// SPDX-License-Identifier: MPL-2.0

//! **What a special text holds**: a business card, a calendar entry, a ringing tone, a logo, a picture message or a
//! bookmark, sent in short messages to a port of the phone of its own, on which the phone takes it for what it is and
//! not for a text. The network
//! (`ngfxe-vnet`'s `smart`) writes the messages; the command line and the apps check the content with the same rules
//! before they give it to the network.
//!
//! The kinds and their ports are the Smart Messaging Specification's (Nokia, 3.0.0); a bookmark is the OTA settings
//! format's (Ericsson and Nokia, 7.0).

/// The most octets of a card, an entry or a bookmark: eight short messages with their headers.
pub const SMART_MAX: usize = 1000;
/// A logo's size in dots.
pub const LOGO: (usize, usize) = (72, 14);
/// A picture message's picture in dots.
pub const PICTURE: (usize, usize) = (72, 28);
/// The most characters of the text under a picture message's picture.
pub const PICTURE_TEXT_MAX: usize = 120;
/// The most notes of a tone: its one pattern counts them, with a tempo and the octaves' changes, in an octet.
pub const NOTES_MAX: usize = 120;
/// The most characters of a tone's name (four bits).
pub const TONE_NAME_MAX: usize = 15;

/// What a special text is.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "kebab-case")
)]
pub enum Smart {
    /// A business card: a vCard.
    Card,
    /// A calendar entry: a vCalendar.
    Entry,
    /// A ringing tone, given in RTTTL ([`Tone`]).
    Tone,
    /// The operator's logo, in place of its name on the idle screen: [`dots`] of [`LOGO`].
    Logo,
    /// A caller group's logo: [`dots`] of [`LOGO`].
    GroupLogo,
    /// A picture message: [`dots`] of [`PICTURE`] and, after a space, the text under it.
    Picture,
    /// A bookmark for the browser: its address and, after a space, its name.
    Bookmark,
}

impl Smart {
    /// Every kind.
    pub const ALL: [Smart; 7] = [
        Smart::Card,
        Smart::Entry,
        Smart::Tone,
        Smart::Logo,
        Smart::GroupLogo,
        Smart::Picture,
        Smart::Bookmark,
    ];

    /// Its name, on the command line and in the apps.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Smart::Card => "card",
            Smart::Entry => "entry",
            Smart::Tone => "tone",
            Smart::Logo => "logo",
            Smart::GroupLogo => "group-logo",
            Smart::Picture => "picture",
            Smart::Bookmark => "bookmark",
        }
    }

    /// The kind a name says.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Smart> {
        Smart::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The port of the phone that takes it.
    #[must_use]
    pub const fn port(self) -> u16 {
        match self {
            Smart::Card => 9204,
            Smart::Entry => 9205,
            Smart::Tone => 5505,
            Smart::Logo => 5506,
            Smart::GroupLogo => 5507,
            Smart::Picture => 5514,
            Smart::Bookmark => 49999,
        }
    }
}

/// Why a special text is not sent ([`smart`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum NoSmart {
    /// The content is not what its kind holds: no vCard, no vCalendar, no tone in RTTTL, no picture of its size, no
    /// page's address.
    Content,
    /// It takes more than [`SMART_MAX`] octets, a tone more than [`NOTES_MAX`] notes, a picture's text more than
    /// [`PICTURE_TEXT_MAX`] characters.
    Long,
}

/// Whether the network can send `content` as `kind`.
///
/// # Errors
///
/// [`NoSmart`]: why not.
pub fn smart(kind: Smart, content: &str) -> Result<(), NoSmart> {
    let holds = match kind {
        Smart::Card => wrapped(content, "VCARD"),
        Smart::Entry => wrapped(content, "VCALENDAR"),
        Smart::Tone => {
            let tone = Tone::parse(content).ok_or(NoSmart::Content)?;
            return if tone.notes().count() > NOTES_MAX {
                Err(NoSmart::Long)
            } else {
                Ok(())
            };
        }
        Smart::Logo | Smart::GroupLogo => dots(content, LOGO).is_some_and(|(_, rest)| rest.is_empty()),
        Smart::Picture => {
            let text = dots(content, PICTURE).and_then(|(_, rest)| match rest {
                "" => Some(rest),
                _ => rest.strip_prefix(' '),
            });
            if text.is_some_and(|t| t.chars().count() > PICTURE_TEXT_MAX) {
                return Err(NoSmart::Long);
            }
            // the picture's text goes in ISO 8859-1
            text.is_some_and(|t| t.chars().all(|c| c <= '\u{FF}' && !c.is_control()))
        }
        Smart::Bookmark => {
            let (url, name) = bookmark(content);
            crate::push::service(url, "") != Err(crate::push::NoService::Address) && !name.is_empty()
        }
    };
    if !holds {
        return Err(NoSmart::Content);
    }
    if content.len() > SMART_MAX {
        return Err(NoSmart::Long);
    }
    Ok(())
}

/// The dots of a picture of `size` at the start of `content`, and what follows them: its rows from the top, a dot a bit
/// from the left, the ink's set, in hexadecimal digits.
#[must_use]
pub fn dots(content: &str, size: (usize, usize)) -> Option<(&str, &str)> {
    let (digits, rest) = content.split_at_checked((size.0 / 8).saturating_mul(size.1).saturating_mul(2))?;
    digits.bytes().all(|b| b.is_ascii_hexdigit()).then_some((digits, rest))
}

/// A bookmark's address and name.
#[must_use]
pub fn bookmark(content: &str) -> (&str, &str) {
    let (url, name) = content.split_once(' ').unwrap_or((content, ""));
    (url, name.trim())
}

/// Whether `content` is a `what` of the vCard family: its first and last lines say so, in either case.
fn wrapped(content: &str, what: &str) -> bool {
    let line = |l: Option<&str>, word: &str| {
        l.and_then(|l| l.trim().split_once(':'))
            .is_some_and(|(k, v)| k.trim().eq_ignore_ascii_case(word) && v.trim().eq_ignore_ascii_case(what))
    };
    let mut lines = content.lines().filter(|l| !l.trim().is_empty());
    let first = lines.next();
    line(first, "BEGIN") && line(lines.next_back(), "END")
}

/// A note of a [`Tone`].
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Note {
    /// The tone of its octave, from 1 (C) to 12 (B); none in a pause.
    pub pitch: Option<u8>,
    /// Its octave, 4 (A is 440 Hz) to 7.
    pub octave: u8,
    /// Its length: the whole note's halved so many times, 0 to 5.
    pub halved: u8,
    /// Half as long again.
    pub dotted: bool,
}

/// A melody in RTTTL: `NAME:d=4,o=5,b=100:NOTES`, the notes by commas, each a length (1, 2, 4, 8, 16, 32; the default
/// `d`), a tone (`c` to `b`, `h` too, a `#` after it; `p` a pause), an octave (4 to 7; the default `o`) and a dot, which
/// may stand before the octave too. `b` is the quarter notes a minute.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Tone<'t> {
    /// Its name.
    pub name: &'t str,
    /// Quarter notes a minute.
    pub beats: u16,
    halved: u8,
    octave: u8,
    notes: &'t str,
}

impl<'t> Tone<'t> {
    /// The melody `text` holds; none where it is not whole: an unknown setting, a note that can't be read, no note.
    #[must_use]
    pub fn parse(text: &'t str) -> Option<Tone<'t>> {
        let mut parts = text.trim().splitn(3, ':');
        let (name, settings, notes) = (parts.next()?.trim(), parts.next()?, parts.next()?);
        let mut t = Tone {
            name,
            beats: 63,
            halved: 2,
            octave: 6,
            notes,
        };
        for s in settings.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let (k, v) = s.split_once('=')?;
            let v: u16 = v.trim().parse().ok()?;
            match k.trim() {
                "d" | "D" => t.halved = halved(v)?,
                "o" | "O" => t.octave = u8::try_from(v).ok().filter(|o| (4..=7).contains(o))?,
                "b" | "B" => t.beats = Some(v).filter(|b| (25..=900).contains(b))?,
                _ => return None,
            }
        }
        let printable = name.len() <= TONE_NAME_MAX && name.bytes().all(|b| b == b' ' || b.is_ascii_graphic());
        let whole = t.words().all(|w| t.note(w).is_some()) && t.words().next().is_some();
        (printable && whole).then_some(t)
    }

    /// Its notes, in order.
    pub fn notes(self) -> impl Iterator<Item = Note> + use<'t> {
        self.words().filter_map(move |w| self.note(w))
    }

    fn words(self) -> impl Iterator<Item = &'t str> + use<'t> {
        self.notes.split(',').map(str::trim).filter(|w| !w.is_empty())
    }

    fn note(&self, w: &str) -> Option<Note> {
        let at = w.find(|c: char| !c.is_ascii_digit())?;
        let (length, rest) = w.split_at(at);
        let halved = if length.is_empty() {
            self.halved
        } else {
            halved(length.parse().ok()?)?
        };
        let mut c = rest.chars();
        let mut pitch: Option<u8> = match c.next()?.to_ascii_lowercase() {
            'p' => None,
            'c' => Some(1),
            'd' => Some(3),
            'e' => Some(5),
            'f' => Some(6),
            'g' => Some(8),
            'a' => Some(10),
            'b' | 'h' => Some(12),
            _ => return None,
        };
        let mut rest = c.as_str();
        if let Some(r) = rest.strip_prefix('#') {
            // neither E nor B has a tone between itself and the next
            pitch = pitch.filter(|p| !matches!(p, 5 | 12)).map(|p| p.saturating_add(1));
            pitch?;
            rest = r;
        }
        let mut octave = self.octave;
        let mut dotted = false;
        for c in rest.chars() {
            match c {
                '.' if !dotted => dotted = true,
                '4'..='7' => octave = (c as u8).saturating_sub(b'0'),
                _ => return None,
            }
        }
        Some(Note {
            pitch,
            octave,
            halved,
            dotted,
        })
    }
}

/// How often a whole note is halved for a `1/of` note.
fn halved(of: u16) -> Option<u8> {
    (of.is_power_of_two() && of <= 32).then(|| of.trailing_zeros() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec::Vec;

    #[test]
    fn a_melody_note_by_note() {
        let t = Tone::parse("Scale:d=4,o=5,b=100:c,8d#6,16p,2h.,e.7").unwrap();
        assert_eq!((t.name, t.beats), ("Scale", 100));
        let n: Vec<_> = t.notes().map(|n| (n.pitch, n.octave, n.halved, n.dotted)).collect();
        assert_eq!(
            n,
            [
                (Some(1), 5, 2, false),
                (Some(4), 6, 3, false),
                (None, 5, 4, false),
                (Some(12), 5, 1, true),
                (Some(5), 7, 2, true),
            ]
        );
        let t = Tone::parse("::a").unwrap();
        assert_eq!(
            (t.name, t.beats, t.notes().next().unwrap().octave),
            ("", 63, 6),
            "RTTTL's own defaults"
        );
        for bad in [
            "",
            "Scale",
            "Scale:d=4",
            "Scale:d=4:",
            "Scale:d=3:c",
            "Scale:o=8:c",
            "Scale:b=5:c",
            "Scale:x=1:c",
            "Scale::c,k",
            "Scale::e#",
            "Scale::c8",
            "A name too long.:d=4:c",
        ] {
            assert_eq!(Tone::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn each_kind_holds_its_own() {
        let card = "BEGIN:VCARD\r\nVERSION:2.1\r\nN:Doe;Jane\r\nTEL:+15550100\r\nEND:VCARD\r\n";
        let entry = "begin:vcalendar\nEND:VCALENDAR";
        assert_eq!(smart(Smart::Card, card), Ok(()));
        assert_eq!(smart(Smart::Entry, entry), Ok(()));
        assert_eq!(smart(Smart::Card, entry), Err(NoSmart::Content));
        assert_eq!(smart(Smart::Card, "BEGIN:VCARD"), Err(NoSmart::Content), "cut short");
        let long: String = "BEGIN:VCARD\n"
            .chars()
            .chain("x".repeat(SMART_MAX).chars())
            .chain("\nEND:VCARD".chars())
            .collect();
        assert_eq!(smart(Smart::Card, &long), Err(NoSmart::Long));

        assert_eq!(smart(Smart::Logo, &"0".repeat(252)), Ok(()));
        assert_eq!(smart(Smart::GroupLogo, &"f".repeat(251)), Err(NoSmart::Content));
        assert_eq!(smart(Smart::Logo, &"0".repeat(253)), Err(NoSmart::Content));
        assert_eq!(smart(Smart::Logo, &"g".repeat(252)), Err(NoSmart::Content));

        let picture = |text: &str| "0".repeat(504) + text;
        assert_eq!(smart(Smart::Picture, &picture("")), Ok(()));
        assert_eq!(smart(Smart::Picture, &picture(" Grüße")), Ok(()));
        assert_eq!(
            smart(Smart::Picture, &picture("Hi")),
            Err(NoSmart::Content),
            "no space between"
        );
        assert_eq!(smart(Smart::Picture, &picture(" Їжак")), Err(NoSmart::Content));
        assert_eq!(smart(Smart::Picture, &picture(&" x".repeat(61))), Err(NoSmart::Long));

        assert_eq!(smart(Smart::Bookmark, "http://a.operator/ News"), Ok(()));
        assert_eq!(
            smart(Smart::Bookmark, "http://a.operator/"),
            Err(NoSmart::Content),
            "no name"
        );
        assert_eq!(smart(Smart::Bookmark, "a.operator News"), Err(NoSmart::Content));

        let notes = |n: usize| {
            ["T:d=4:c"]
                .into_iter()
                .chain(core::iter::repeat_n(",c", n - 1))
                .collect::<String>()
        };
        assert_eq!(smart(Smart::Tone, &notes(NOTES_MAX)), Ok(()));
        assert_eq!(smart(Smart::Tone, &notes(NOTES_MAX + 1)), Err(NoSmart::Long));
        for k in Smart::ALL {
            assert_eq!(Smart::from_name(k.name()), Some(k));
        }
    }
}
