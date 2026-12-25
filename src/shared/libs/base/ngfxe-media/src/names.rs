// SPDX-License-Identifier: MPL-2.0

//! What a phone's file is called on a person's computer, in an archive and on the screen. The phone's names come from
//! strangers as often as from the person, so one classification of a name's characters ([`class`]) and one list of the
//! names Windows keeps for its devices ([`reserved`]) serve every caller, whatever host it runs on:
//!
//! - controls and Unicode's format characters (the ones that reorder a name, join it or take no room) are left out, so a
//!   name never shows as what it is not;
//! - the characters a file system refuses become `_`, and trailing and leading dots and spaces go;
//! - a saved file ends in its kind's extension, and one of no known kind in an ending that only names data
//!   ([`host_file_name`]): which endings a computer runs, or acts on just by showing them, is never asked;
//! - a path is built from such names alone ([`zip_path`]), so it is relative and holds no `..`;
//! - in a batch each path is free of the ones before it on every computer ([`Taken`]).
//!
//! The tools' own output paths percent-encode where these leave out or replace (`ngfxe-fw-vfs`'s `safe_path`), by the
//! same classification.

use alloc::borrow::ToOwned;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;

use crate::kind::{Kind, extension_of};

/// What a name's character is to a file system and to a person's eye.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Class {
    /// It stands as it is.
    Plain,
    /// A control or a format character: it has no place in a name.
    Hidden,
    /// Windows refuses it, or a path is split at it: `\ / : * ? " < > |`.
    Refused,
}

/// Unicode's format characters (general category Cf, Unicode 16), as inclusive ranges, with the line and the paragraph
/// separator.
const FORMAT: [(char, char); 22] = [
    ('\u{AD}', '\u{AD}'),
    ('\u{600}', '\u{605}'),
    ('\u{61C}', '\u{61C}'),
    ('\u{6DD}', '\u{6DD}'),
    ('\u{70F}', '\u{70F}'),
    ('\u{890}', '\u{891}'),
    ('\u{8E2}', '\u{8E2}'),
    ('\u{180E}', '\u{180E}'),
    ('\u{200B}', '\u{200F}'),
    ('\u{2028}', '\u{202E}'),
    ('\u{2060}', '\u{2064}'),
    ('\u{2066}', '\u{206F}'),
    ('\u{FEFF}', '\u{FEFF}'),
    ('\u{FFF9}', '\u{FFFB}'),
    ('\u{110BD}', '\u{110BD}'),
    ('\u{110CD}', '\u{110CD}'),
    ('\u{13430}', '\u{1343F}'),
    ('\u{1BCA0}', '\u{1BCA3}'),
    ('\u{1D173}', '\u{1D17A}'),
    ('\u{E0001}', '\u{E0001}'),
    ('\u{E0020}', '\u{E007F}'),
    // noncharacters of the plane a phone's names are in
    ('\u{FFFE}', '\u{FFFF}'),
];

/// What `c` is in a name.
#[must_use]
pub fn class(c: char) -> Class {
    if c.is_control() || FORMAT.iter().any(|(a, z)| (*a..=*z).contains(&c)) {
        Class::Hidden
    } else if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
        Class::Refused
    } else {
        Class::Plain
    }
}

/// Whether Windows takes `name` for one of its devices: `CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `COM` or `LPT`
/// with a digit (a superscript 1, 2 or 3 too), any case, with or without an extension, spaces before it or not.
#[must_use]
pub fn reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ');
    let is = |word: &str| stem.eq_ignore_ascii_case(word);
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].into_iter().any(is) {
        return true;
    }
    let mut chars = stem.chars();
    let last = chars.next_back();
    let port = chars.as_str();
    (port.eq_ignore_ascii_case("COM") || port.eq_ignore_ascii_case("LPT"))
        && last.is_some_and(|c| c.is_ascii_digit() || matches!(c, '\u{B9}' | '\u{B2}' | '\u{B3}'))
}

/// The endings of no kind's own that only name data: plain bytes, and the phones' sounds and pictures no [`Kind`] is for.
const DATA: [&str; 10] = ["3g2", "bin", "dat", "imy", "mmf", "mxmf", "nrt", "rmf", "tif", "tiff"];

/// What a file of no known kind is given after a name that ends in anything else.
const HARMLESS: &str = "bin";

/// What `name` ends in after its last dot: an extension, when no space is in it ("St. Petersburg harbour" has none).
fn ending(name: &str) -> Option<&str> {
    extension_of(name).filter(|e| !e.contains(char::is_whitespace))
}

/// Whether `ext` is a number's end.
fn number(ext: &str) -> bool {
    !ext.is_empty() && ext.bytes().all(|b| b.is_ascii_digit())
}

/// Whether a file of no known kind may end in `ext` (any case): a computer opens it as a picture, a sound, a video or plain
/// data, or not at all, as after a number's dot (`v1.2`). A Java archive runs, and a page or a layout may hold a script or
/// name an address.
#[must_use]
pub fn only_data(ext: &str) -> bool {
    match Kind::of_extension(ext) {
        Some(Kind::Jar | Kind::Html | Kind::Wml | Kind::Smil | Kind::Xml) => false,
        Some(_) => true,
        None => DATA.iter().any(|d| d.eq_ignore_ascii_case(ext)) || number(ext),
    }
}

/// The longest name written, in UTF-16 units (Windows counts a whole path's) and in bytes (Linux counts a name's).
const MAX_UNITS: usize = 120;
const MAX_BYTES: usize = 200;

/// `name` with its hidden characters left out, its refused ones `_`, and the dots and spaces around it gone; may be
/// empty.
fn clean(name: &str) -> String {
    let out: String = name
        .chars()
        .filter_map(|c| match class(c) {
            Class::Plain => Some(c),
            Class::Refused => Some('_'),
            Class::Hidden => None,
        })
        .collect();
    trim(&out).to_owned()
}

/// `s` without the dots and spaces around it.
fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// `stem` (`fallback` when empty) and `ext` as one name no device has and no longer than a name may be.
fn finish(stem: &str, ext: &str, fallback: &str) -> String {
    let stem = if stem.is_empty() { fallback } else { stem };
    let dotted = if ext.is_empty() {
        String::new()
    } else {
        format!(".{ext}")
    };
    // the start of the stem that leaves room for the extension and what stands before it
    let after = |guard: &str| {
        let mut units = dotted.encode_utf16().count().saturating_add(guard.len());
        let mut bytes = dotted.len().saturating_add(guard.len());
        let cut: String = stem
            .chars()
            .take_while(|c| {
                units = units.saturating_add(c.len_utf16());
                bytes = bytes.saturating_add(c.len_utf8());
                units <= MAX_UNITS && bytes <= MAX_BYTES
            })
            .collect();
        format!("{guard}{}{dotted}", trim(&cut))
    };
    // a device's name may be what the cut leaves
    let name = after("");
    if reserved(&name) { after("_") } else { name }
}

/// What the phone's file `name`, of `kind`, is saved as on any computer: a name that is never empty, a device's or too
/// long, with its kind's extension. An extension of the kind's own stays as the phone wrote it, another kind's is replaced,
/// and after any other ending the kind's is added. A file of no known kind keeps its ending when it only names data
/// ([`only_data`]), else gets `.bin` after its whole name; without an ending it stays as it is. A JAR gets `.jar`: a caller
/// that saves one from outside the phone's apps passes [`Kind::Zip`].
#[must_use]
pub fn host_file_name(name: &str, kind: Kind) -> String {
    let name = clean(name);
    let ext = ending(&name).unwrap_or_default();
    let stem = name.strip_suffix(ext).map_or(name.as_str(), trim);
    match kind.extension() {
        Some(_) if kind.extensions().iter().any(|k| k.eq_ignore_ascii_case(ext)) => finish(stem, ext, "file"),
        Some(own) if Kind::of_extension(ext).is_some() => finish(stem, own, "file"),
        Some(own) => finish(&name, own, "file"),
        None if only_data(ext) => finish(stem, ext, "file"),
        None => {
            // what is left of a name that was cut may end in something the whole one did not
            let whole = finish(&name, "", "file");
            if ending(&whole).is_none_or(only_data) {
                whole
            } else {
                finish(&name, HARMLESS, "file")
            }
        }
    }
}

/// The endings of a Series 60 phone's own files that no computer runs, or acts on by showing them: its programs' and their
/// parts', its databases and pictures.
const SERIES60: [&str; 12] = [
    "aif", "app", "cdb", "db", "fep", "gdr", "mbm", "mdl", "mif", "rsc", "skn", "tsk",
];

/// What the file `name` of a Series 60 phone's drive is saved as on any computer, by its name alone: as
/// [`host_file_name`] names one of no known kind, the endings of the phone's own files kept.
#[must_use]
pub fn drive_file_name(name: &str) -> String {
    let whole = own_file_name(name);
    let own = |e: &str| SERIES60.iter().any(|s| s.eq_ignore_ascii_case(e));
    if ending(&whole).is_some_and(own) {
        whole
    } else {
        host_file_name(name, Kind::Unknown)
    }
}

/// `name` as any computer takes it, its ending as it is: of a file whose maker is known, as the ones in a phone's ROM are.
#[must_use]
pub fn own_file_name(name: &str) -> String {
    finish(&clean(name), "", "file")
}

/// What the phone's folder `name` is called on any computer: never empty, a device's, or with an ending that makes it more
/// than a folder (a program's bundle, a place of Windows' own). A number's dot stays: `v1.2`.
#[must_use]
pub fn folder_name(name: &str) -> String {
    let name = clean(name);
    let out = finish(&name, "", "folder");
    if ending(&out).is_none_or(number) {
        out
    } else {
        finish(&name.replace('.', "_"), "", "folder")
    }
}

/// The path in an archive, or under a chosen folder, of the phone's file `name`, of `kind`, in `folders`: `/`-separated
/// safe names, never absolute, never `..`.
#[must_use]
pub fn zip_path<'n>(folders: impl IntoIterator<Item = &'n str>, name: &str, kind: Kind) -> String {
    let mut out = String::new();
    for f in folders {
        out.push_str(&folder_name(f));
        out.push('/');
    }
    out.push_str(&host_file_name(name, kind));
    out
}

/// The phone's `name` as a screen or a terminal shows it: its hidden characters left out, the rest as it is.
#[must_use]
pub fn display_name(name: &str) -> String {
    let shown: String = name.chars().filter(|c| class(*c) != Class::Hidden).collect();
    shown.trim().to_owned()
}

/// The paths a batch has taken: a computer that ignores case, or the difference between a letter and its mark as one
/// character or two, sees each path once, and no file where a folder is. However many files have one name, each is named
/// in a bounded number of tries.
#[derive(Clone, Default, Debug)]
pub struct Taken {
    files: Keys,
    folders: Keys,
    /// Each folder's name, by the path it was asked for under.
    named: BTreeMap<String, String>,
    /// The number after the last one given past [`OWN_NUMBERS`], whichever name got it.
    next: u32,
}

/// The last number a name is tried with from 2 on. Past it all names share one count.
const OWN_NUMBERS: u32 = 20;

impl Taken {
    /// `path` (`/`-separated safe names) when no file or folder has it yet, else the same with a number: `a (2).jpg`.
    /// What is returned is taken.
    pub fn free(&mut self, path: &str) -> String {
        let (folders, file) = path.rsplit_once('/').unwrap_or(("", path));
        let mut out = String::new();
        for f in folders.split('/').filter(|f| !f.is_empty()) {
            let asked = format!("{out}{f}");
            // once given, no file takes it: it stays the folder's
            if let Some(name) = self.named.get(&asked) {
                out.clone_from(name);
            } else {
                let files = &self.files;
                let name = numbered(f, None, &mut self.next, |n| !files.has(&format!("{out}{n}")));
                out.push_str(&name);
                self.folders.add(&out);
                self.named.insert(asked, out.clone());
            }
            out.push('/');
        }
        let (files, folders) = (&self.files, &self.folders);
        let name = numbered(file, ending(file), &mut self.next, |n| {
            let full = format!("{out}{n}");
            !files.has(&full) && !folders.has(&full)
        });
        out.push_str(&name);
        self.files.add(&out);
        out
    }
}

/// `name`, or the first of `name (2)`, `name (3)`, … up to [`OWN_NUMBERS`] that is `free`, or the first from `next` on; the
/// number before the extension `ext`.
fn numbered(name: &str, ext: Option<&str>, next: &mut u32, free: impl Fn(&str) -> bool) -> String {
    if free(name) {
        return name.to_owned();
    }
    let stem = ext
        .and_then(|e| name.strip_suffix(e)?.strip_suffix('.'))
        .unwrap_or(name);
    let with = |n: u32| match ext {
        Some(e) => format!("{stem} ({n}).{e}"),
        None => format!("{stem} ({n})"),
    };
    if let Some(found) = (2..=OWN_NUMBERS).map(with).find(|n| free(n)) {
        return found;
    }
    // a number is passed over once for every path that has it already, whatever is named next
    let mut n = (*next).max(OWN_NUMBERS.saturating_add(1));
    while n < u32::MAX && !free(&with(n)) {
        n = n.saturating_add(1);
    }
    *next = n.saturating_add(1);
    with(n)
}

/// Paths compared as the least careful file system does. Without a table of Unicode's compositions, a path that holds a
/// combining mark is compared by its outline ([`outline`]), which may take two different names for one, never one for
/// two; a path without any, as phones write them, by its lower case alone.
#[derive(Clone, Default, Debug)]
struct Keys {
    /// Every path's lower case.
    lower: BTreeSet<String>,
    /// Every path's outline.
    outlines: BTreeSet<String>,
    /// The outlines of the paths that hold a mark.
    marked: BTreeSet<String>,
    /// How often a path was looked up.
    #[cfg(test)]
    looked: core::cell::Cell<usize>,
}

impl Keys {
    fn has(&self, path: &str) -> bool {
        #[cfg(test)]
        self.looked.set(self.looked.get().saturating_add(1));
        let (shape, marks) = outline(path);
        self.lower.contains(&path.to_lowercase())
            || self.marked.contains(&shape)
            || marks && self.outlines.contains(&shape)
    }

    fn add(&mut self, path: &str) {
        let (shape, marks) = outline(path);
        self.lower.insert(path.to_lowercase());
        if marks {
            self.marked.insert(shape.clone());
        }
        self.outlines.insert(shape);
    }
}

/// Whether `c` joins the character before it.
fn joins(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36F}' | '\u{483}'..='\u{487}' | '\u{591}'..='\u{5C7}' | '\u{64B}'..='\u{65F}' | '\u{670}'
        | '\u{93C}' | '\u{1160}'..='\u{11FF}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}' | '\u{3099}' | '\u{309A}' | '\u{FE20}'..='\u{FE2F}')
}

/// `path` in lower case with `*` for every letter that is, or could be written as, a letter and a mark; and whether it
/// holds a mark.
fn outline(path: &str) -> (String, bool) {
    let mut out = String::with_capacity(path.len());
    let mut marks = false;
    for c in path.chars() {
        if joins(c) {
            marks = true;
            if !out.ends_with('*') {
                out.pop();
                out.push('*');
            }
        } else if c.is_ascii() || matches!(c, '\u{2000}'..='\u{2FFF}' | '\u{3400}'..='\u{9FFF}' | '\u{1F000}'..) {
            // ASCII, symbols and ideographs have no composed form
            out.extend(c.to_lowercase());
        } else {
            out.push('*');
        }
    }
    (out, marks)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    use alloc::string::ToString;
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn a_saved_file_has_its_kind_s_extension() {
        let save = |n, k| host_file_name(n, k);
        assert_eq!(save("Image001.jpg", Kind::Jpeg), "Image001.jpg");
        assert_eq!(save("Image001.JPEG", Kind::Jpeg), "Image001.JPEG");
        assert_eq!(
            save("Tone.mid", Kind::Amr),
            "Tone.amr",
            "what it is, not what it is called"
        );
        assert_eq!(save("Tone", Kind::Amr), "Tone.amr");
        assert_eq!(save("v1.2", Kind::Text), "v1.2.txt");
        assert_eq!(save("photo.exe", Kind::Jpeg), "photo.exe.jpg");
        assert_eq!(save("game.jar", Kind::Jar), "game.jar");
        assert_eq!(
            save("game.jar", Kind::Zip),
            "game.zip",
            "a JAR only where the caller says so"
        );
    }

    /// A file nothing is known of ends in what names data, or in `.bin` after its own name; none of the endings a computer
    /// acts on has to be known here.
    #[test]
    fn a_file_of_no_known_kind_ends_harmlessly() {
        let save = |n: &str| host_file_name(n, Kind::Unknown);
        for same in [
            "data.dat",
            "a.BIN",
            "Tune.nrt",
            "a.mid",
            "a.AMR",
            "a.3gp",
            "a.jad",
            "a.nth",
            "a.jpg",
            "St. Petersburg",
            "FIM_perm_id",
            "v1.2",
        ] {
            assert_eq!(save(same), trim(same));
        }
        for other in [
            "a.exe",
            "a.LNK",
            "a.jar",
            "a.html",
            "a.library-ms",
            "a.searchConnector-ms",
            "a.settingcontent-ms",
            "a.appinstaller",
            "a.vhdx",
            "a.py",
            "a.{21EC2020-3AEA-1069-A2DD-08002B30309D}",
            "a.an-ending-of-more-letters-than-any-has",
        ] {
            assert_eq!(save(other), format!("{other}.bin"));
            assert_eq!(save(&save(other)), save(other), "saved again as itself");
        }
        // what a cut leaves: no ending of its own either
        let cut = |tail: &str| save(&format!("{}{tail}", "x".repeat(MAX_UNITS - 4)));
        assert_eq!(cut(".exe and more"), format!("{}.bin", "x".repeat(MAX_UNITS - 4)));
        assert_eq!(cut(".mid and more"), format!("{}.mid", "x".repeat(MAX_UNITS - 4)));
    }

    #[test]
    fn a_name_never_hides_or_escapes() {
        let save = |n| host_file_name(n, Kind::Jpeg);
        assert_eq!(save("a\u{202E}gpj.exe"), "agpj.exe.jpg");
        assert_eq!(save("a\u{200B}\u{FEFF}\u{2066}b\u{7}\u{9F}.jpg"), "ab.jpg");
        assert_eq!(save("../../a\\b:c.jpg"), "_.._a_b_c.jpg");
        assert_eq!(save("a.exe. . "), "a.exe.jpg");
        assert_eq!(save(".."), "file.jpg");
        assert_eq!(save("\u{202E}"), "file.jpg");
        assert_eq!(host_file_name(" . ", Kind::Unknown), "file");
        assert_eq!(display_name(" a\u{202E}b/c\n "), "ab/c");
    }

    #[test]
    fn a_name_is_never_a_device_s() {
        let save = |n: &str| host_file_name(n, Kind::Jpeg);
        assert_eq!(save("COM\u{B9}.jpg"), "_COM\u{B9}.jpg");
        assert_eq!(save("con .jpg"), "_con.jpg");
        assert_eq!(save("CON"), "_CON.jpg");
        assert_eq!(save("nul.tar.jpg"), "_nul.tar.jpg");
        for n in ["com0", "LPT0", "lpt\u{B3}.txt", "conin$", "CONOUT$ .x", "Aux.", "com9 "] {
            assert!(reserved(n), "{n}");
            assert!(!reserved(&host_file_name(n, Kind::Unknown)), "{n}");
            assert!(!reserved(&folder_name(n)), "{n}");
        }
        for n in ["COM10", "COM", "console", "COMA", "my con", "lpt\u{B4}"] {
            assert!(!reserved(n), "{n}");
        }
        // the cut leaves a device's name, and then no longer one
        let far = " ".repeat(130);
        assert_eq!(save(&format!("NUL{far}x.jpg")), "_NUL.jpg");
        assert_eq!(host_file_name(&format!("NUL{far}x"), Kind::Unknown), "_NUL");
        assert_eq!(folder_name(&format!("CON{far}x")), "_CON");
        let long = save(&format!("nul.{}.jpg", "x".repeat(300)));
        assert!(long.starts_with("_nul.x") && long.len() == MAX_UNITS, "{long}");
    }

    #[test]
    fn a_name_is_cut_by_units_and_by_bytes() {
        let long = host_file_name(&"x".repeat(300), Kind::Jpeg);
        assert_eq!(long.len(), MAX_UNITS);
        assert!(long.ends_with("x.jpg"));
        let wide = host_file_name(&"\u{5716}".repeat(300), Kind::Jpeg);
        assert!(wide.len() <= MAX_BYTES && wide.ends_with("\u{5716}.jpg"));
        // the cut leaves no space before the extension
        assert_eq!(
            host_file_name(&format!("{} {}", "x".repeat(115), "y".repeat(9)), Kind::Jpeg),
            format!("{}.jpg", "x".repeat(115))
        );
    }

    #[test]
    fn a_path_is_made_of_safe_names() {
        assert_eq!(
            zip_path(["Gallery", "..", "C:", "x.app"], "../a.gif", Kind::Gif),
            "Gallery/folder/C_/x_app/_a.gif"
        );
        assert_eq!(folder_name("v1.2"), "v1.2");
        assert_eq!(folder_name("St. Petersburg"), "St. Petersburg");
        assert_eq!(folder_name("x.{2227A280-3AEA}"), "x_{2227A280-3AEA}");
        assert_eq!(
            folder_name(&format!("{}.app and more", "x".repeat(MAX_UNITS - 4))).find('.'),
            None
        );
        assert_eq!(zip_path([], "a", Kind::Gif), "a.gif");
    }

    #[test]
    fn a_batch_takes_each_path_once() {
        let mut t = Taken::default();
        let names = ["COM\u{B9}.jpg", "con .jpg", "a.jpg", "A.JPG"];
        let got: Vec<String> = names.iter().map(|n| t.free(&host_file_name(n, Kind::Jpeg))).collect();
        assert_eq!(got, ["_COM\u{B9}.jpg", "_con.jpg", "a.jpg", "A (2).JPG"]);
        assert_eq!(t.free("a.jpg"), "a (3).jpg");
        // the same letter as one character and as two
        assert_eq!(t.free("\u{E9}.jpg"), "\u{E9}.jpg");
        assert_eq!(t.free("e\u{301}.jpg"), "e\u{301} (2).jpg");
        // without marks, other letters are other names
        let mut t = Taken::default();
        assert_eq!(t.free("\u{43F}.jpg"), "\u{43F}.jpg");
        assert_eq!(t.free("\u{440}.jpg"), "\u{440}.jpg");
    }

    /// The lookups that name `paths`.
    fn lookups(paths: impl Iterator<Item = String>) -> usize {
        let mut t = Taken::default();
        let mut seen = BTreeSet::new();
        for p in paths {
            let free = t.free(&p);
            assert!(seen.insert(free.to_lowercase()), "{free}");
        }
        t.files.looked.get() + t.folders.looked.get()
    }

    /// Naming a batch takes work by its files' count, not by its square: one name for all of them, names numbered already,
    /// letters whose marks make them one, and a folder where files stand.
    #[test]
    fn a_crowd_of_one_name_is_named_in_bounded_work() {
        const N: u32 = 3000;
        let most = N as usize * 2 * (2 * OWN_NUMBERS as usize + 4);
        let n = lookups((0..N).map(|_| String::from("a.jpg")));
        assert!(n <= most, "one name: {n}");
        let letter = |k: u32| char::from_u32(0x400 + k % 200).unwrap_or('a');
        let n = lookups(
            (2..N)
                .map(|k| format!("\u{435}\u{301} ({k}).jpg"))
                .chain([String::from("\u{435}\u{301}.jpg")])
                .chain((0..N).map(|k| format!("{}.jpg", letter(k)))),
        );
        assert!(n <= most, "letters and marks: {n}");
        let n = lookups(
            [String::from("a")]
                .into_iter()
                .chain((2..N).map(|k| format!("a ({k})")))
                .chain((0..N).map(|k| format!("a/{k}"))),
        );
        assert!(n <= most, "a folder where files stand: {n}");
        // and it is one folder for all that is in it
        let mut t = Taken::default();
        for _ in 0..50 {
            t.free("b");
        }
        let (x, y) = (t.free("b/x"), t.free("b/y"));
        assert_eq!(x.strip_suffix('x'), y.strip_suffix('y'));
        // a few of one name keep the numbers a person expects
        let mut t = Taken::default();
        let got: Vec<String> = (0..4).map(|_| t.free("St. Petersburg")).collect();
        assert_eq!(got[3], "St. Petersburg (4)");
        for k in 1..30 {
            let free = t.free("a.jpg");
            assert!(k == 1 && free == "a.jpg" || free == format!("a ({k}).jpg"), "{free}");
        }
    }

    #[test]
    fn a_file_never_stands_where_a_folder_does() {
        let mut t = Taken::default();
        assert_eq!(t.free("A/x"), "A/x");
        assert_eq!(t.free("a"), "a (2)");
        assert_eq!(t.free("b"), "b");
        assert_eq!(t.free("B/x"), "B (2)/x");
        assert_eq!(t.free("B/y"), "B (2)/y");
        assert_eq!(t.free("B/X").to_string(), "B (2)/X (2)");
    }
}
