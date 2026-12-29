// SPDX-License-Identifier: MPL-2.0

//! A kept `keymap.ini` that an earlier version wrote, read by this one ([`kept`]): today's built-in map with what the
//! person changed laid over it.
//!
//! An app writes its whole built-in map into the file, so the file holds the person's lines among that version's own. The
//! lines of each earlier built-in map stand in `keymaps/earlier/`; the one with the fewest lines apart from the file's is
//! the version it came from. A line of the file that isn't in it is the person's, and so is the lack of one that is; the
//! rest follow today's map. When the built-in map of a released version changes, that version's lines join them.

use super::{KeyMap, parse, web_default_text};
use crate::ini::{IniNext, IniReader};
use crate::keycode::{KeySpec, parse_spec};

/// The lines of the built-in maps of the earlier versions, the latest first.
const EARLIER: [&str; 3] = [
    include_str!("../../keymaps/earlier/after-0.4.9.ini"),
    include_str!("../../keymaps/earlier/0.4.9.ini"),
    include_str!("../../keymaps/earlier/0.4.6.ini"),
];

/// A line `PC KEY = VALUE` of a section.
#[derive(Clone, Debug)]
struct Line {
    /// The section's name in small letters.
    section: String,
    key: KeySpec,
    /// The line, as it is written, without its comment.
    text: String,
    /// What it names, in small letters: empty where it names nothing.
    value: String,
}

impl Line {
    /// Whether both say something of the same key in the same section.
    fn same_key(&self, other: &Line) -> bool {
        self.section == other.section && self.key == other.key
    }

    /// Whether both say the same.
    fn same(&self, other: &Line) -> bool {
        self.same_key(other) && self.value == other.value
    }

    /// The line taken out: its key presses nothing; a shortcut's is no line at all.
    fn unbound(&self) -> Line {
        let key = self.text.split('=').next().unwrap_or_default().trim_end();
        let shortcut = self.section == "shortcuts.web";
        Line {
            text: if shortcut { String::new() } else { format!("{key} =") },
            value: String::new(),
            ..self.clone()
        }
    }
}

/// A map's lines; `None` where one can't be read or a key has two in a section: such a map is refused, with the reason,
/// as it stands.
fn lines_of(text: &str) -> Option<Vec<Line>> {
    let mut lines: Vec<Line> = Vec::new();
    for next in IniReader::new(text) {
        let IniNext::Pair(pair) = next else { return None };
        let value = pair.value.split(';').next().unwrap_or_default().trim_end();
        let section = match pair.section.to_ascii_lowercase() {
            none if none.is_empty() => "keys".to_owned(),
            section => section,
        };
        let line = Line {
            section,
            key: parse_spec(&pair.key)?.0,
            text: format!("{} = {value}", pair.key),
            value: value.to_ascii_lowercase(),
        };
        if lines.iter().any(|l| l.same_key(&line)) {
            return None;
        }
        lines.push(line);
    }
    Some(lines)
}

/// The lines of `a` that `b` hasn't.
fn lacking<'a>(a: &'a [Line], b: &[Line]) -> Vec<&'a Line> {
    a.iter().filter(|x| !b.iter().any(|y| x.same(y))).collect()
}

/// Today's built-in map.
struct Today {
    text: String,
    lines: Vec<Line>,
    map: KeyMap,
}

impl Today {
    fn new() -> Today {
        let text = web_default_text();
        Today {
            lines: lines_of(&text).unwrap_or_default(),
            map: parse(&text, None, false).map,
            text,
        }
    }

    /// Whether it says what a line does, with a line of its own or by the key's name.
    fn says(&self, line: &Line) -> bool {
        let keyboard = match line.section.as_str() {
            "keys" => Some(false),
            "keys.keyboard" => Some(true),
            _ => None,
        };
        let follows = |keyboard| {
            let at = self.map.section(keyboard).iter().find(|e| e.key == line.key);
            at.map_or("", |e| e.target.as_str()).eq_ignore_ascii_case(&line.value)
        };
        self.lines.iter().any(|l| l.same(line)) || keyboard.is_some_and(follows)
    }

    /// Its text with `changes` over it: a changed line stands in the place of the text's for its key, the others stand
    /// below the last line of their section.
    fn with(&self, mut changes: Vec<Line>) -> String {
        let mut out: Vec<String> = self.text.lines().map(str::to_owned).collect();
        let mut ends: Vec<(String, usize)> = Vec::new();
        for next in IniReader::new(&self.text) {
            let IniNext::Pair(pair) = next else { continue };
            let at = pair.line as usize - 1;
            let key = parse_spec(&pair.key).map(|(key, _)| key);
            let of = |c: &Line| c.section == pair.section && Some(c.key) == key;
            if let Some(i) = changes.iter().position(of) {
                out[at] = changes.remove(i).text;
            }
            ends.retain(|(section, _)| *section != pair.section);
            ends.push((pair.section, at + 1));
        }
        // from the text's end, so that the places before it stay
        for (section, at) in ends.into_iter().rev() {
            let more = changes.iter().filter(|c| c.section == section && !c.text.is_empty());
            let mut more: Vec<String> = more.map(|c| c.text.clone()).collect();
            if !more.is_empty() {
                let head = ["", "; your own lines, from your map of an earlier version"];
                more.splice(0..0, head.map(str::to_owned));
                out.splice(at..at, more);
            }
        }
        out.join("\n") + "\n"
    }
}

/// The key map a host reads from its kept `keymap.ini`, whose text is `text`: today's built-in map, with a person's
/// changes laid over it, where an earlier version wrote the text; otherwise the text itself, as the person left it. Of
/// an earlier map's comments none stays: the host keeps the text beside the new one once that is written
/// ([`is_earlier`]).
#[must_use]
pub fn kept(text: String) -> String {
    let Some(theirs) = lines_of(&text) else { return text };
    let earlier = EARLIER.iter().filter_map(|t| lines_of(t));
    let apart = |map: &Vec<Line>| lacking(map, &theirs).len() + lacking(&theirs, map).len();
    let Some(from) = earlier.min_by_key(apart) else {
        return text;
    };
    let today = Today::new();
    // written by this version, or a short map of a person's own, which has few lines of any
    if apart(&from) >= apart(&today.lines) || lacking(&from, &theirs).len() * 2 > from.len() {
        return text;
    }
    let own = lacking(&theirs, &from);
    // what the person took out; a section that they have no line in is as it was
    let gone = from.iter().filter(|b| {
        let of_section = |l: &Line| l.section == b.section;
        theirs.iter().any(of_section) && !theirs.iter().any(|l| l.same_key(b))
    });
    let changes = own.into_iter().cloned().chain(gone.map(Line::unbound));
    let laid = today.with(changes.filter(|c| !today.says(c)).collect());
    if parse(&laid, None, false).is_ok() { laid } else { text }
}

/// Whether an earlier version wrote a kept `keymap.ini`, so that [`kept`] reads another text from it.
#[must_use]
pub fn is_earlier(text: &str) -> bool {
    kept(text.to_owned()) != text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keycode::{Code, Mods};

    /// The text that a released version wrote as its first `keymap.ini`, LF line ends.
    fn released() -> [String; 3] {
        [
            include_str!("../../tests/fixtures/keymap-0.4.5.ini"),
            include_str!("../../tests/fixtures/keymap-0.4.6.ini"),
            include_str!("../../tests/fixtures/keymap-0.4.9.ini"),
        ]
        .map(|text| text.replace("\r\n", "\n"))
    }

    /// What `code` presses by `[keys]` in a kept text.
    fn pressed(text: &str, code: Code) -> Option<String> {
        let p = parse(&kept(text.to_owned()), None, false);
        assert!(p.is_ok(), "{:?}", p.errors);
        p.map.lookup(KeySpec::new(code, Mods::NONE)).map(str::to_owned)
    }

    #[test]
    fn the_lines_of_the_released_maps_are_the_data() {
        for (text, data) in released().iter().zip([EARLIER[2], EARLIER[2], EARLIER[1]]) {
            let [released, data] = [text, data].map(|t| lines_of(t).expect("a map"));
            assert!(released.len() > 50);
            assert!(lacking(&released, &data).is_empty() && lacking(&data, &released).is_empty());
        }
    }

    /// A map that nobody changed, or changed in its comments alone, is today's, whatever its line ends.
    #[test]
    fn an_earlier_map_without_a_change_is_todays() {
        let today = web_default_text();
        for text in released().into_iter().chain(EARLIER.map(str::to_owned)) {
            assert_eq!(kept(text.replace('\n', "\r\n")), today);
            assert_eq!(kept(text.replacen("the digits", "my digits", 1)), today);
            assert_eq!(kept(text.clone()), today);
            assert!(is_earlier(&text));
        }
        assert_eq!(kept(today.clone()), today);
        assert!(!is_earlier(&today));
    }

    /// What a person changed stays theirs: a line added, one changed, one taken out, a shortcut moved. The rest is
    /// today's.
    #[test]
    fn a_persons_changes_are_laid_over_todays_map() {
        for text in released() {
            let added = format!("{text}\n[keys]\nN = lsk ; mine\n");
            assert_eq!(pressed(&added, Code::KeyN).as_deref(), Some("lsk"));
            let changed = text.replacen("F4 = end", "F4 = volup", 1);
            assert_eq!(pressed(&changed, Code::F4).as_deref(), Some("volup"));
            assert_eq!(pressed(&changed, Code::F3).as_deref(), Some("send"));
            let moved = text.replacen("P = power", "O = power", 1);
            assert_eq!(pressed(&moved, Code::KeyO).as_deref(), Some("power"));
            let out = text.replacen("F4 = end\n", "", 1).replacen("Up = up\n", "", 1);
            assert_eq!([Code::F4, Code::ArrowUp].map(|c| pressed(&out, c)), [None, None]);
            assert_eq!(pressed(&out, Code::ArrowDown).as_deref(), Some("down"));
            let shortcut = text.replacen("Alt+Shift+T = sms", "Alt+Shift+Q = sms", 1);
            let laid = kept(shortcut);
            assert!(laid.contains("\nAlt+Shift+Q = sms\n") && !laid.contains("Alt+Shift+T"));
            for text in [added, changed, moved, out, laid] {
                // read once more, as the file that the person saves
                let once = kept(text);
                assert_eq!(kept(once.clone()), once);
            }
        }
    }

    /// The text of this version stays as the person left it, and so do a short map of their own and one with an error.
    #[test]
    fn a_map_of_this_version_stays_as_it_is() {
        let today = web_default_text();
        for text in [
            today.replacen("F4 = end", "F4 = clear", 1),
            today.replacen("F4 = end", "", 1),
            format!("{today}\n[keys]\nN = lsk\n"),
            "[keys]\nS = *\nF1 = lsk\n".to_owned(),
            format!("{}\nnonsense\n", released()[2]),
            format!("{}\n[keys]\nF4 = end\n", released()[2]),
            String::new(),
        ] {
            assert_eq!(kept(text.clone()), text);
        }
    }
}
