// SPDX-License-Identifier: MPL-2.0

//! **How a text goes**: the two alphabets of a short message, how many messages a text takes, and where it is cut, and
//! who it may come from. The network (`ngfxe-vnet`) sends a text in [`parts`], from a [`sender`]; the apps count the
//! parts and check the sender for the person who types, by the page's twin of these rules.
//!
//! A short message holds 140 octets (23.040 s9.2.3.24): 160 characters of the default alphabet, or 70 of UCS-2, which
//! a text goes in as a whole as soon as one of its characters is not in the default alphabet. A longer text goes in
//! several messages, its parts. Each carries a header of six octets that the phone joins them by (concatenated short
//! messages, 23.040 s9.2.3.24.1), so a part holds 153 characters, or 67.
//!
//! A text may be for a program in the phone that waits at a port, a Java program's `sms://:5000`, and not for its user
//! ([`port_parts`]). The ports stand in the same header, so each message holds a little less.

/// 23.038's default alphabet (s6.2.1), its 128 septets in order; [`ESCAPE`] announces one of [`GSM7_MORE`].
pub const GSM7: &str = "@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞ\x1bÆæßÉ !\"#¤%&'()*+,-./0123456789:;<=>?¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà";

/// The alphabet's second table (23.038 s6.2.1.1), by septet: each is written after an [`ESCAPE`].
pub const GSM7_MORE: [(u8, char); 10] = [
    (0x0A, '\u{0C}'),
    (0x14, '^'),
    (0x28, '{'),
    (0x29, '}'),
    (0x2F, '\\'),
    (0x3C, '['),
    (0x3D, '~'),
    (0x3E, ']'),
    (0x40, '|'),
    (0x65, '€'),
];

/// The septet that announces one of the second table.
pub const ESCAPE: u8 = 0x1B;

/// The most messages a text goes in: the most a phone ngfxe runs joins into one message (measured on each shipped
/// build, with the DSP's own code and the stand-in: six at most; the others join three or four, one none). A longer
/// text would never be read whole, so the network takes none.
pub const PARTS_MAX: usize = 6;

/// The octets of the header's element that names a text's ports (23.040 s9.2.3.24.4): its number, its length and two
/// ports of two octets.
const PORTS_OCTETS: usize = 6;

/// The octets of the element that a part's place in its text goes in (23.040 s9.2.3.24.1).
const CONCAT_OCTETS: usize = 5;

/// The most digits of a number a text comes from (23.040 s9.1.2.5: ten octets of two digits each).
pub const NUMBER_MAX: usize = 20;

/// The most characters of a name a text comes from (23.040 s9.1.2.5: ten octets of seven-bit characters hold eleven).
pub const NAME_MAX: usize = 11;

/// Who a text comes from, by the type of its address (23.040 s9.1.2.5).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Sender {
    /// A number: digits, `+` first when it is international.
    Number,
    /// A name, which the phone shows in its place: an alphanumeric address.
    Name,
}

/// Why a text's sender is neither a number nor a name ([`sender_of`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum NoSender {
    /// Nothing, or spaces alone.
    Blank,
    /// A character a name can't hold: one outside the default alphabet's first table (the euro sign, a bracket, a
    /// letter of another script), or a control character.
    Char(char),
    /// A name of more than [`NAME_MAX`] characters.
    Long,
}

/// Whether a name can hold `c`: a character of the default alphabet's first table, a septet of its own (23.038 s6.2.1),
/// and no control character.
fn in_name(c: char) -> bool {
    !c.is_control() && matches!(septets(c), Some((None, _)))
}

/// What `from` is as a text's sender: a number of 1 to [`NUMBER_MAX`] digits, `+` first when it is international, or a
/// name of 1 to [`NAME_MAX`] characters of the default alphabet's first table (letters, digits, spaces and its signs,
/// such as `-`, `&` or `é`), not spaces alone, as networks send a sender's name (23.040 s9.1.2.5); else why not: the
/// first character a name can't hold, before a name too long.
///
/// # Errors
///
/// [`NoSender`]: why `from` is no sender.
pub fn sender_of(from: &str) -> Result<Sender, NoSender> {
    if from.trim_matches(' ').is_empty() {
        return Err(NoSender::Blank);
    }
    let digits = from.strip_prefix('+').unwrap_or(from);
    if !digits.is_empty() && digits.len() <= NUMBER_MAX && digits.bytes().all(|b| b.is_ascii_digit()) {
        return Ok(Sender::Number);
    }
    if let Some(c) = from.chars().find(|&c| !in_name(c)) {
        return Err(NoSender::Char(c));
    }
    if from.chars().count() > NAME_MAX {
        return Err(NoSender::Long);
    }
    Ok(Sender::Name)
}

/// What `from` is as a text's sender ([`sender_of`]); `None` for neither.
#[must_use]
pub fn sender(from: &str) -> Option<Sender> {
    sender_of(from).ok()
}

/// The alphabet a text goes in.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Alphabet {
    /// 23.038's default alphabet, seven bits a character.
    Gsm7,
    /// UCS-2, sixteen bits a character.
    Ucs2,
}

impl Alphabet {
    /// The alphabet `text` goes in: the default one where it has every character, else UCS-2.
    #[must_use]
    pub fn of(text: &str) -> Alphabet {
        if text.chars().all(|c| septets(sent(c)).is_some()) {
            Alphabet::Gsm7
        } else {
            Alphabet::Ucs2
        }
    }

    /// The room of a message that is a text's only one, in the alphabet's characters.
    #[must_use]
    pub const fn alone(self) -> usize {
        match self {
            Alphabet::Gsm7 => 160,
            Alphabet::Ucs2 => 70,
        }
    }

    /// The room of one part of several, its header taken off.
    #[must_use]
    pub const fn part(self) -> usize {
        match self {
            Alphabet::Gsm7 => 153,
            Alphabet::Ucs2 => 67,
        }
    }

    /// The room of a message under a header whose elements take `octets`, in the alphabet's characters: of its 140
    /// octets the header takes one more, its length, and in the default alphabet the text starts at the next whole
    /// septet. No element is no header.
    #[must_use]
    const fn under(self, octets: usize) -> usize {
        let header = if octets == 0 { 0 } else { octets.saturating_add(1) };
        match self {
            Alphabet::Gsm7 => 160usize.saturating_sub(header.saturating_mul(8).div_ceil(7)),
            Alphabet::Ucs2 => 140usize.saturating_sub(header) / 2,
        }
    }

    /// What `c` takes of that room: two for one of the second table, which its [`ESCAPE`] announces, and two in UCS-2
    /// for one past U+FFFF (an emoji), which goes as a surrogate pair.
    #[must_use]
    pub fn takes(self, c: char) -> usize {
        match self {
            Alphabet::Gsm7 => match septets(sent(c)) {
                Some((Some(_), _)) => 2,
                _ => 1,
            },
            Alphabet::Ucs2 => sent(c).len_utf16(),
        }
    }
}

/// `c` as it is sent: a control character has no place in a text and goes as `?`, but for a new line and a new page.
#[must_use]
pub const fn sent(c: char) -> char {
    match c {
        '\n' | '\r' | '\u{0C}' => c,
        '\0'..='\x1F' | '\x7F'..='\u{9F}' => '?',
        _ => c,
    }
}

/// `c` in the default alphabet: its septet, with the [`ESCAPE`] before it for one of the second table. `None` for a
/// character in neither table.
#[must_use]
pub fn septets(c: char) -> Option<(Option<u8>, u8)> {
    let first = (0u8..).zip(GSM7.chars()).find(|&(s, g)| g == c && s != ESCAPE);
    if let Some((s, _)) = first {
        return Some((None, s));
    }
    let second = GSM7_MORE.iter().find(|&&(_, g)| g == c);
    second.map(|&(s, _)| (Some(ESCAPE), s))
}

/// Cuts `text` where the network does: whole where one message holds it, else in parts filled one after the other. No
/// character is cut in two. An empty text is one empty message.
#[must_use]
pub fn parts(text: &str) -> Parts<'_> {
    cut(text, 0)
}

/// Cuts a `text` for a port as [`parts`] does one for the user: a message holds 152 characters of it, or 66 in UCS-2,
/// and one part of several 146, or 64.
#[must_use]
pub fn port_parts(text: &str) -> Parts<'_> {
    cut(text, PORTS_OCTETS)
}

/// Cuts `text`, whose every message has elements of `octets` in its header: whole where one message holds it, else in
/// parts, which have their place in the header too.
fn cut(text: &str, octets: usize) -> Parts<'_> {
    let alphabet = Alphabet::of(text);
    let all = text.chars().fold(0usize, |n, c| n.saturating_add(alphabet.takes(c)));
    let alone = alphabet.under(octets);
    let room = if all <= alone {
        alone
    } else {
        alphabet.under(octets.saturating_add(CONCAT_OCTETS))
    };
    parts_of(text, alphabet, room)
}

/// `text` cut after every `room` places of `alphabet`.
pub(crate) const fn parts_of(text: &str, alphabet: Alphabet, room: usize) -> Parts<'_> {
    Parts {
        rest: Some(text),
        alphabet,
        room,
    }
}

/// A text's parts ([`parts`]).
#[derive(Clone, Debug)]
pub struct Parts<'a> {
    rest: Option<&'a str>,
    alphabet: Alphabet,
    room: usize,
}

impl Parts<'_> {
    /// The alphabet every part goes in.
    #[must_use]
    pub const fn alphabet(&self) -> Alphabet {
        self.alphabet
    }
}

impl<'a> Iterator for Parts<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let text = self.rest?;
        let mut used = 0usize;
        // where the first character that no longer fits stands
        let cut = text.char_indices().find_map(|(at, c)| {
            used = used.saturating_add(self.alphabet.takes(c));
            (used > self.room).then_some(at)
        });
        let (part, rest) = match cut.and_then(|at| text.split_at_checked(at)) {
            Some((part, rest)) => (part, Some(rest)),
            None => (text, None),
        };
        self.rest = rest;
        Some(part)
    }
}

#[cfg(test)]
mod tests {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::*;

    /// `n` times `c`.
    fn run(c: char, n: usize) -> String {
        core::iter::repeat_n(c, n).collect()
    }

    /// The characters in each part of `text`.
    fn lengths(text: &str) -> Vec<usize> {
        parts(text).map(|p| p.chars().count()).collect()
    }

    /// The rooms the module's head names: 140 octets less the header. A text for a port has less than one for the user.
    #[test]
    fn a_header_takes_its_room() {
        for (alphabet, alone, part, port, port_part) in
            [(Alphabet::Gsm7, 160, 153, 152, 146), (Alphabet::Ucs2, 70, 67, 66, 64)]
        {
            assert_eq!((alphabet.alone(), alphabet.part()), (alone, part));
            assert_eq!((alphabet.under(0), alphabet.under(CONCAT_OCTETS)), (alone, part));
            assert_eq!(alphabet.under(PORTS_OCTETS), port);
            assert_eq!(alphabet.under(PORTS_OCTETS + CONCAT_OCTETS), port_part);
        }
        let lengths = |text: &str| port_parts(text).map(|p| p.chars().count()).collect::<Vec<_>>();
        assert_eq!(lengths(""), [0]);
        assert_eq!(lengths(&run('a', 152)), [152]);
        assert_eq!(lengths(&run('a', 153)), [146, 7]);
        assert_eq!(lengths(&run('ї', 66)), [66]);
        assert_eq!(lengths(&run('ї', 130)), [64, 64, 2]);
    }

    /// The standard's tables: 128 septets, the escape in its place, the second table's characters in neither's way.
    #[test]
    fn the_alphabet_is_the_standards() {
        assert_eq!(GSM7.chars().count(), 128);
        assert_eq!(GSM7.chars().nth(usize::from(ESCAPE)), Some('\x1b'));
        assert_eq!(septets('A'), Some((None, 0x41)));
        assert_eq!(septets('@'), Some((None, 0x00)));
        assert_eq!(septets('à'), Some((None, 0x7F)));
        assert_eq!(septets('€'), Some((Some(ESCAPE), 0x65)));
        assert_eq!(septets('\x1b'), None, "the escape is no character");
        assert_eq!(septets('ї'), None);
        for (_, c) in GSM7_MORE {
            assert!(!GSM7.contains(c), "{c:?} is in the second table alone");
        }
    }

    #[test]
    fn a_text_of_160_is_one_message_and_of_161_two() {
        assert_eq!(lengths(""), [0]);
        assert_eq!(lengths(&run('a', 160)), [160]);
        assert_eq!(lengths(&run('a', 161)), [153, 8]);
        assert_eq!(lengths(&run('a', 306)), [153, 153]);
        assert_eq!(lengths(&run('a', 307)), [153, 153, 1]);
        assert_eq!(parts("a").alphabet(), Alphabet::Gsm7);
    }

    #[test]
    fn one_character_outside_the_alphabet_takes_the_whole_text_to_ucs2() {
        let mut t = run('a', 69);
        t.push('ї');
        assert_eq!((parts(&t).alphabet(), lengths(&t)), (Alphabet::Ucs2, Vec::from([70])));
        t.push('a');
        assert_eq!(lengths(&t), [67, 4]);
        // the alphabet has é and Δ, so they change nothing
        assert_eq!(parts("café Δ").alphabet(), Alphabet::Gsm7);
    }

    #[test]
    fn no_character_is_cut_in_two() {
        // 152 and a euro sign of two septets: past the part's 153, so the sign starts the next part
        let mut t = run('a', 152);
        t.push('€');
        t.push_str(&run('b', 10));
        assert_eq!(lengths(&t), [152, 11]);
        // 66 and an emoji of two units: past the part's 67
        let mut t = run('ї', 66);
        t.push('😀');
        t.push_str(&run('ї', 10));
        assert_eq!(lengths(&t), [66, 11]);
        assert_eq!(parts(&t).collect::<String>(), t, "the parts are the text");
    }

    #[test]
    fn a_text_comes_from_a_number_or_a_name() {
        use NoSender::{Blank, Char, Long};
        for (from, is) in [
            ("+15551234", Ok(Sender::Number)),
            ("12345678901234567890", Ok(Sender::Number)),
            // too many digits for a number, too many characters for a name
            ("123456789012345678901", Err(Long)),
            ("+", Ok(Sender::Name)),
            ("", Err(Blank)),
            ("   ", Err(Blank)),
            ("MyBank", Ok(Sender::Name)),
            ("Bank 24", Ok(Sender::Name)),
            ("12a", Ok(Sender::Name)),
            ("Abcdefghijk", Ok(Sender::Name)),
            ("Abcdefghijkl", Err(Long)),
            ("+MyBank", Ok(Sender::Name)),
            // the default alphabet's signs and letters
            ("My-Bank", Ok(Sender::Name)),
            ("Zürich", Ok(Sender::Name)),
            ("A&B £5 @ é", Ok(Sender::Name)),
            // what its first table has no septet for: the second table's, another script's, a control character
            ("My€Bank", Err(Char('€'))),
            ("[Bank]", Err(Char('['))),
            ("Банк", Err(Char('Б'))),
            ("ç", Err(Char('ç'))),
            ("A\nB", Err(Char('\n'))),
            // the character said before the length
            ("Abcdefghijk€", Err(Char('€'))),
        ] {
            assert_eq!(sender_of(from), is, "{from:?}");
            assert_eq!(sender(from), is.ok(), "{from:?}");
        }
    }

    #[test]
    fn a_control_character_goes_as_a_question_mark() {
        assert_eq!(parts("a\tb\0c\x1b").alphabet(), Alphabet::Gsm7);
        assert_eq!(
            [sent('\t'), sent('\n'), sent('\u{85}'), sent('é')],
            ['?', '\n', '?', 'é']
        );
    }
}
