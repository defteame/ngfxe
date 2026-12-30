// SPDX-License-Identifier: MPL-2.0

//! `ngfxe files list|save|export SOURCE`: a phone's own files out of its flash, with no machine, by the rules the apps have
//! (`ngfxe-app-files`): the source a flash image, a phone instance's folder, or the zip *Export phone instance* makes, each with
//! the memory card that goes with it, or a memory card's file or raw image alone.
//! A save and an export never write over a file, and never inside a git work tree.
//!
//! `list --json` prints an object a line, `ngfxe.files.entry/1` (`schemas/ngfxe.files.entry-1.schema.json`). The message
//! store's files are no files here, as in the apps: their names hold the senders' numbers. An export has them as multimedia
//! messages, each in a folder of its own.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use clap::{Args as ClapArgs, Subcommand, ValueEnum};
use ngfxe_app_files::card::{Image, told};
use ngfxe_app_files::native::disk::{self, Meanwhile, To};
use ngfxe_app_files::native::{Memory, listed, read_flash};
use ngfxe_app_files::reader::{CARD_MAX, MadeFrom, NAND, Row, time_text};
use ngfxe_app_files::{About, Batch, Chosen, Head, Reader};
use ngfxe_app_model::folder::{CARD_FILE, MEDIA_DIR, NOR_FILE, PREBUILT_FILE, PhoneRecord, RECORD_FILE};
use ngfxe_app_proto::protocol::{FileGroup, FilesSaved};
use ngfxe_app_shell::image::{PhoneImage, firmware_words, identify_bytes, model_words};
use ngfxe_app_shell::zip;
use ngfxe_host::console::{Console, To as Stream};
use ngfxe_host::exit;

/// `ngfxe files`' commands.
#[derive(Subcommand, Debug)]
pub(crate) enum Cmd {
    /// List the phone's files
    List {
        #[command(flatten)]
        source: Source,
        /// A JSON object a file, one a line
        #[arg(long)]
        json: bool,
    },
    /// Save files into a folder, each under a name of its own
    Save {
        #[command(flatten)]
        source: Source,
        /// The files: each a path as `list` prints it, a folder's, or a name (none: every file)
        #[arg(value_name = "FILE")]
        files: Vec<String>,
        /// The folder (made if missing; never inside a git work tree)
        #[arg(short, long, value_name = "DIR")]
        out: PathBuf,
    },
    /// Export everything: the phone's folders as they are, with a README
    Export {
        #[command(flatten)]
        source: Source,
        /// The folder the export's own goes into (never inside a git work tree)
        #[arg(short, long, value_name = "DIR")]
        out: PathBuf,
        /// One zip in that folder
        #[arg(long)]
        zip: bool,
        /// These kinds only
        #[arg(long, value_enum, value_delimiter = ',', value_name = "KIND,…")]
        kinds: Vec<Kind>,
    },
}

/// What is read.
#[derive(ClapArgs, Debug)]
pub(crate) struct Source {
    /// A flash image, a phone instance's folder, the zip Export phone instance makes, or a memory card
    #[arg(value_name = "SOURCE")]
    source: PathBuf,
    /// The flash image the phone was made from, to tell the files it came with (a phone instance keeps their list): a
    /// die the factory made (its stamp.json beside it) gives all of its files, another image all but those in a
    /// person's own folders
    #[arg(long, value_name = "IMAGE")]
    made_from: Option<PathBuf>,
    /// Leave out the files that came with the phone
    #[arg(long)]
    no_prebuilt: bool,
}

/// The kinds of files, as the apps name them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Kind {
    /// Photos and videos
    Photos,
    /// Other pictures
    Pictures,
    /// Tones and recordings
    Sounds,
    /// Music
    Music,
    /// Java apps and games
    Apps,
    /// Themes
    Themes,
    /// Multimedia messages (an export's)
    Messages,
    /// Everything else
    Other,
    /// The drives whole, the system's files too, where the phone has them (an export's)
    FileSystem,
}

impl Kind {
    const ALL: [Kind; 9] = [
        Kind::Photos,
        Kind::Pictures,
        Kind::Sounds,
        Kind::Music,
        Kind::Apps,
        Kind::Themes,
        Kind::Messages,
        Kind::Other,
        Kind::FileSystem,
    ];

    /// The kind of a person's files it is; `None` of the drives.
    const fn group(self) -> Option<FileGroup> {
        Some(match self {
            Kind::Photos => FileGroup::Photos,
            Kind::Pictures => FileGroup::Pictures,
            Kind::Sounds => FileGroup::Sounds,
            Kind::Music => FileGroup::Music,
            Kind::Apps => FileGroup::Apps,
            Kind::Themes => FileGroup::Themes,
            Kind::Messages => FileGroup::Messages,
            Kind::Other => FileGroup::Other,
            Kind::FileSystem => return None,
        })
    }
}

/// A phone read: its files and what it is.
struct Phone {
    reader: Reader,
    about: About,
    /// It was imported: what is saved from it is marked as from the internet.
    elsewhere: bool,
}

/// What a source holds: the flash, the list of its pre-built files and its record, where it has them.
#[derive(Default)]
struct Held {
    flash: Memory,
    /// The memory card's file, or its raw image.
    card: Option<Vec<u8>>,
    prebuilt: Option<String>,
    record: Option<PhoneRecord>,
}

/// What `image` is, for the files it gives a phone made from it: a die the factory made when its stamp sits beside it
/// (`stamp.json`, which names what the factory laid), else an image brought in.
fn made_from(image: &Path) -> MadeFrom {
    let stamped = std::fs::read_to_string(image.with_file_name("stamp.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_some_and(|v| v.get("laid").is_some());
    if stamped {
        MadeFrom::Factory
    } else {
        MadeFrom::Elsewhere
    }
}

/// The phone's memory in the file at `p`, with its NAND's or its DiskOnChip's beside it.
fn memory(p: &Path) -> Result<Memory, String> {
    read_flash(p).map_err(|e| format!("{}: {e}", p.display()))
}

/// The memory card in the file at `p`: a card's file, or a raw image with a volume on it, as a flash image is neither.
fn card_in(p: &Path) -> Result<Option<Vec<u8>>, String> {
    let said = |e: std::io::Error| format!("{}: {e}", p.display());
    if std::fs::metadata(p).map_err(said)?.len() > CARD_MAX as u64 {
        return Ok(None);
    }
    let bytes = std::fs::read(p).map_err(said)?;
    Ok(Image::open(&bytes)
        .is_ok_and(|c| told(&c).unread.is_none())
        .then_some(bytes))
}

/// The phone instance in the folder `dir`.
fn folder(dir: &Path) -> Result<Held, String> {
    let flash = dir.join(MEDIA_DIR).join(NOR_FILE);
    if !flash.is_file() {
        return Err(format!(
            "{}: no phone's memory in it ({MEDIA_DIR}/{NOR_FILE})",
            dir.display()
        ));
    }
    let text = |name: &str| std::fs::read_to_string(dir.join(name)).ok();
    let flash = memory(&flash)?;
    Ok(Held {
        card: std::fs::read(dir.join(MEDIA_DIR).join(CARD_FILE)).ok(),
        flash,
        prebuilt: text(PREBUILT_FILE),
        record: text(RECORD_FILE).as_deref().and_then(PhoneRecord::from_toml),
    })
}

/// The phone instance in an exported zip.
fn archive(path: &Path, bytes: &[u8]) -> Result<Held, String> {
    let i = zip::instance(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let medium = format!("{MEDIA_DIR}/{NOR_FILE}");
    let beside = Path::new(&medium).with_extension(NAND);
    let mut h = Held::default();
    let (mut nor, mut nand) = (Vec::new(), Vec::new());
    for (rel, b) in i.files {
        if rel == medium {
            nor = b;
        } else if Path::new(&rel) == beside {
            nand = b;
        } else if rel == format!("{MEDIA_DIR}/{CARD_FILE}") {
            h.card = Some(b);
        } else if rel == PREBUILT_FILE {
            h.prebuilt = String::from_utf8(b).ok();
        } else if rel == RECORD_FILE {
            h.record = std::str::from_utf8(&b).ok().and_then(PhoneRecord::from_toml);
        }
    }
    if !nor.is_empty() {
        h.flash = Memory::of(nor, nand).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(h)
}

/// What `path` holds.
fn held(path: &Path) -> Result<Held, String> {
    if path.is_dir() {
        return folder(path);
    }
    let said = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut head = [0; 4];
    let n = std::fs::File::open(path)
        .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
        .map_err(said)?;
    if head[..n] == *b"PK\x03\x04" {
        return archive(path, &std::fs::read(path).map_err(said)?);
    }
    if let Some(card) = card_in(path)? {
        return Ok(Held {
            card: Some(card),
            ..Held::default()
        });
    }
    let flash = memory(path)?;
    Ok(Held {
        flash,
        card: std::fs::read(path.with_extension(ngfxe_emu_session::open::media::MMC)).ok(),
        ..Held::default()
    })
}

/// The phone `s` names, read.
fn open(s: &Source) -> Result<Phone, String> {
    let h = held(&s.source)?;
    let mut img = PhoneImage {
        path: s.source.clone(),
        ..PhoneImage::default()
    };
    identify_bytes(&mut img, h.flash.nor());
    let (y, m, d) = ngfxe_host::local::today();
    let known = |words: String, of: &str| if of.is_empty() { String::new() } else { words };
    let about = About {
        name: h.record.as_ref().map(|r| r.name.clone()).unwrap_or_default(),
        model: known(model_words(&img.product), &img.product),
        firmware: known(firmware_words(&img.version), &img.version),
        today: format!("{y:04}-{m:02}-{d:02}"),
    };
    let mut reader = Reader::new("");
    let caps = ngfxe_catalogue::content_caps(&img.product, &img.version);
    reader.card_drive(caps.and_then(ngfxe_app_shell::image::card_letter));
    match (&s.made_from, &h.prebuilt) {
        (Some(image), _) => {
            reader
                .prebuilt_of(&memory(image)?.bytes, made_from(image))
                .map_err(|e| format!("{}: {e}", image.display()))?;
        }
        (None, Some(tsv)) => reader.prebuilt(tsv),
        (None, None) => {}
    }
    let head = Head {
        whole: true,
        followed: true,
        ..Head::default()
    };
    let alone = h.flash.bytes.is_empty();
    if !alone {
        if let Some(images) = h.flash.images {
            reader.images(images);
        }
        reader.flash(head, h.flash.bytes);
    }
    match (reader.error().map(str::to_owned), &h.card) {
        (None, Some(c)) if alone => reader.card_alone(c),
        (None, Some(c)) => reader.card(Some(c), 0),
        // a Series 60 phone's reader keeps its folders' names, and why its own files are not listed
        (Some(_), Some(c)) if reader.series60() => reader.card(Some(c), 0),
        // a phone whose own files are not read yet: its card's are
        (Some(_), Some(c)) => {
            reader = Reader::new("");
            reader.card_alone(c);
        }
        (Some(e), None) => return Err(format!("{}: {e}", s.source.display())),
        (None, None) => {}
    }
    if s.no_prebuilt && !reader.knows_prebuilt() {
        return Err(
            "--no-prebuilt: which files came with this phone is not known; name its flash image with --made-from"
                .to_owned(),
        );
    }
    Ok(Phone {
        reader,
        about,
        elsewhere: h.record.is_some_and(|r| r.imported),
    })
}

/// A row's path as it is printed.
fn path_of(p: &Phone, r: &Row) -> String {
    let mut s = p.reader.file_of(r).folder.join("/");
    if !s.is_empty() {
        s.push('/');
    }
    s.push_str(&r.shown());
    s
}

/// So many files.
fn count(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

/// The rows `s` takes.
fn rows<'p>(p: &'p Phone, s: &Source) -> impl Iterator<Item = &'p Row> {
    let all = !s.no_prebuilt;
    p.reader.rows().iter().filter(move |r| all || !r.prebuilt)
}

fn list(p: &Phone, s: &Source, as_json: bool, con: &mut Console) {
    if as_json {
        for r in rows(p, s) {
            crate::json::line(con, &listed(r));
        }
        return;
    }
    let (mut files, mut bytes) = (0, 0);
    // an app by its name, beside its JAR
    let apps: BTreeMap<String, String> = (p.reader.view().apps.into_iter())
        .filter_map(|a| Some((a.jar?, format!("{} {}", a.name, a.version.unwrap_or_default()))))
        .collect();
    for r in rows(p, s) {
        files += 1;
        bytes += r.data.len();
        let time = r.entry.time.as_ref().and_then(time_text).unwrap_or_default();
        let app = apps.get(&r.id).map(|a| a.trim_end()).filter(|a| *a != r.shown());
        let marks: Vec<&str> = app.into_iter().chain(r.entry.marks.iter().map(|m| m.name())).collect();
        let mut line = format!(
            "{:>8}  {:<19}  {:<9}  {}",
            r.data.len(),
            time.replace('T', " "),
            r.entry.kind.kind.name(),
            path_of(p, r)
        );
        if !marks.is_empty() {
            line.push_str(&format!("  ({})", marks.join(", ")));
        }
        con.line(Stream::Out, &line);
    }
    con.line(Stream::Out, &format!("{}, {bytes} bytes", count(files)));
    if let Some(why) = p.reader.error() {
        con.line(Stream::Err, &format!("ngfxe files: {why}"));
    }
}

/// The ids of the files named by `names` (a path, a folder's, a name; any case), and the names that name none.
fn named(p: &Phone, s: &Source, names: &[String]) -> (Vec<String>, Vec<String>) {
    let all: Vec<(&Row, String)> = rows(p, s).map(|r| (r, path_of(p, r).to_lowercase())).collect();
    if names.is_empty() {
        return (all.iter().map(|(r, _)| r.id.clone()).collect(), Vec::new());
    }
    let (mut ids, mut none) = (Vec::new(), Vec::new());
    for n in names {
        let want = n.replace('\\', "/").trim_matches('/').to_lowercase();
        let of = |path: &str| {
            let inside = path.strip_prefix(want.as_str()).is_some_and(|r| r.starts_with('/'));
            inside || path == want || path.rsplit('/').next() == Some(want.as_str())
        };
        let mut found = false;
        for (r, _) in all.iter().filter(|(_, path)| of(path)) {
            found = true;
            if !ids.contains(&r.id) {
                ids.push(r.id.clone());
            }
        }
        if !found {
            none.push(n.clone());
        }
    }
    (ids, none)
}

/// A save of a phone at rest: nothing to wait for, nobody to stop it.
struct AtRest<'p>(&'p Reader);

impl Meanwhile for AtRest<'_> {
    fn reader(&self) -> &Reader {
        self.0
    }
    fn go_on(&mut self, _: &Batch) -> bool {
        true
    }
    fn flash(&mut self, _: Instant) -> bool {
        false
    }
}

/// Writes `b` to `to`; what is said of it, and the exit code.
fn write(p: &Phone, mut b: Batch, to: &To, con: &mut Console) -> u8 {
    let s: FilesSaved = match disk::save(&mut b, to, p.elsewhere, &mut AtRest(&p.reader)) {
        Ok(s) => s,
        Err(e) => return refused(con, &e),
    };
    for l in &s.left_out {
        con.line(Stream::Err, &format!("ngfxe files: {}: {}", l.name, l.why));
    }
    let path = s.path.unwrap_or_default();
    con.line(
        Stream::Out,
        &format!("{}, {} bytes: {path}", count(s.files as usize), s.bytes),
    );
    match (s.files, s.left_out.is_empty()) {
        (_, true) => exit::OK,
        (0, false) => exit::FAILURE,
        (_, false) => exit::PARTIAL,
    }
}

fn refused(con: &mut Console, why: &str) -> u8 {
    con.line(Stream::Err, &format!("ngfxe files: {why}"));
    exit::REJECTED
}

/// The command.
pub(crate) fn main(cmd: &Cmd, con: &mut Console) -> u8 {
    let (source, out) = match cmd {
        Cmd::List { source, .. } => (source, None),
        Cmd::Save { source, out, .. } | Cmd::Export { source, out, .. } => (source, Some(out)),
    };
    if let Some(out) = out
        && ngfxe_host::files::inside_git_tree(out)
    {
        return refused(
            con,
            &format!(
                "refusing to write {}: it is inside a git work tree (a phone's files are Nokia's, or a person's own)",
                out.display()
            ),
        );
    }
    let p = match open(source) {
        Ok(p) => p,
        Err(e) => return refused(con, &e),
    };
    match cmd {
        Cmd::List { source, json } => {
            list(&p, source, *json, con);
            exit::OK
        }
        Cmd::Save { source, files, out } => {
            let (ids, none) = named(&p, source, files);
            for n in &none {
                con.line(Stream::Err, &format!("ngfxe files: {n}: no such file on the phone"));
            }
            if ids.is_empty() {
                return exit::REJECTED;
            }
            let b = Batch::save(&p.reader, "", &ids, None, &p.about);
            let code = write(&p, b, &To::Folder(out.clone()), con);
            if none.is_empty() { code } else { exit::PARTIAL }
        }
        Cmd::Export {
            source,
            out,
            zip,
            kinds,
        } => {
            let kinds = if kinds.is_empty() { &Kind::ALL[..] } else { kinds };
            let chosen = Chosen {
                groups: kinds.iter().filter_map(|k| k.group()).collect(),
                prebuilt: !source.no_prebuilt,
                drives: kinds.contains(&Kind::FileSystem),
                personal: None,
            };
            let b = Batch::export(&p.reader, "", &chosen, &p.about);
            if let Err(e) = std::fs::create_dir_all(out) {
                return refused(con, &format!("{}: {e}", out.display()));
            }
            let to = if *zip {
                To::Zip(out.join(format!("{}.zip", b.name)))
            } else {
                To::NewFolder(out.clone())
            };
            write(&p, b, &to, con)
        }
    }
}
