// SPDX-License-Identifier: MPL-2.0

//! A person's skin library, the same on both hosts (`docs/architecture/apps.md#phone-skins`): open a package for the
//! editor (its manifest's canonical text) and save it (version +1, or as a copy under one of the person's ids); read a
//! package back whole and export it (`ngfxe_skin`'s zip: the same bytes); duplicate a built-in or own package under a
//! new id; rename; and keep drafts beside the packages in `skin-drafts/<id>/` (the document as the editor holds it,
//! unchecked, an editor block never read here, and any new pictures), read back, listed and discarded. Imports and kept
//! drafts go to a fresh folder that is then swapped in, so a failed write leaves the old one. Id rules: [`crate::skin`]
//! (`reserved`, `admit`, `removable`). Browser storage: [`stored`] over [`Storage`]; desktop folders: `native::skins`.

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_app_model::store::layout::{SKIN_DRAFT_FILE, SKIN_DRAFTS, SKINS};
use ngfxe_app_proto::face::{Skin as FaceSkin, SkinKind};
use ngfxe_app_proto::protocol::{
    PictureCredit, PictureSource, SkinDraft, SkinDraftDoc, SkinEntry, SkinFileBytes, SkinFileCopy, SkinGlass,
    SkinLibrary, SkinPackage,
};
use ngfxe_skin::v5::{Folder, Kind, MANIFEST, MAX_ID, Package, Rights, Side, file_name_ok, name_ok};
use serde_json::{Value, json};

use crate::skin::{self, Installed, Listed};
use crate::storage::Storage;

/// Why a package may not take an id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdRefused {
    /// No package may have it (it is no folder's name): the words say why.
    Invalid(String),
    /// A built-in package's, or one that moved: a person's package never takes it.
    Reserved(String),
    /// One of the person's own packages has it: that one is replaced, or another id given.
    Mine(String),
}

impl IdRefused {
    /// Its words.
    #[must_use]
    pub fn words(&self) -> &str {
        match self {
            IdRefused::Invalid(w) | IdRefused::Reserved(w) | IdRefused::Mine(w) => w,
        }
    }
}

/// Whether one of the person's packages may take `id`, `mine` being the ids of the imported packages.
///
/// # Errors
/// Why not ([`IdRefused`]).
pub fn id_for(id: &str, mine: &[&str]) -> Result<(), IdRefused> {
    if !name_ok(id, MAX_ID) {
        return Err(IdRefused::Invalid(format!(
            "`{id}` can't be a skin's id: lower-case letters and digits in hyphen-separated words, at most {MAX_ID} \
             characters"
        )));
    }
    if skin::reserved(id) {
        return Err(IdRefused::Reserved(format!(
            "`{id}` is a built-in skin's id: give yours another"
        )));
    }
    if mine.contains(&id) {
        return Err(IdRefused::Mine(format!(
            "`{id}` is one of your skins already: replace it, or give the new one another id"
        )));
    }
    Ok(())
}

/// The id a duplicate of `from` is offered: `from` with `-copy`, then `-copy-2`, `-copy-3`… the first one free.
#[must_use]
pub fn offered_id(from: &str, mine: &[&str]) -> String {
    let first = format!("{from}-copy");
    if id_for(&first, mine).is_ok() {
        return first;
    }
    for n in 2..=u32::MAX {
        let id = format!("{from}-copy-{n}");
        if id_for(&id, mine).is_ok() {
            return id;
        }
    }
    first
}

/// The package `from` copied under the id `id` and the title `title`: its pictures and every other file as they are,
/// its manifest the same but for those two, in its canonical text.
#[must_use]
pub fn copy(from: &Folder, id: &str, title: &str) -> Folder {
    let mut p = from.package.clone();
    id.clone_into(&mut p.id);
    title.clone_into(&mut p.title);
    Folder::new(p, from.files.clone())
}

/// The built-in package `id` whole, from the files a page has beside it (`files`, each name and bytes): its manifest
/// the compiled-in one, each picture held to the SHA-256 and bytes it was built with.
///
/// # Errors
/// No such built-in package, a file it lacks, one of its files missing, or a picture that is not the one it was built
/// with; the message names the file.
pub fn built_in(id: &str, files: Vec<(String, Vec<u8>)>) -> Result<Folder, String> {
    let b = skin::BUILTIN
        .iter()
        .find(|b| b.id == id)
        .ok_or_else(|| format!("{id} is no built-in skin"))?;
    let l = skin::builtin_one(id).ok_or_else(|| format!("{id} is no built-in skin"))?;
    let shipped = l.package.shipped();
    let mut out = BTreeMap::new();
    for (name, bytes) in files {
        if name == MANIFEST {
            continue;
        }
        if !shipped.contains(&name.as_str()) {
            return Err(format!("{name} is not a file of the built-in skin {id}"));
        }
        if let Some(p) = l.picture(&name) {
            skin::served(id, p, &bytes)?;
        }
        out.insert(name, bytes);
    }
    if let Some(n) = shipped.iter().find(|n| !out.contains_key(**n)) {
        return Err(format!("{n} of the built-in skin {id} is missing"));
    }
    Folder::from_parts(b.manifest, out)
}

/// A package opened for the editor ([`opened`]): its manifest's canonical text, and the pictures a frontend loads of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// The manifest's canonical text (`ngfxe_skin::v5::Package::to_json`).
    pub manifest: String,
    /// The pictures a frontend loads of the package, by name (each view's picture, once): a built-in package's beside
    /// the page, an imported one's by `Command::SkinFile`.
    pub files: Vec<String>,
    /// Its pictures that are a built-in package's, by their bytes ([`builtin_pictures`]: a view's picture whose SHA-256
    /// is a built-in picture's), all of a built-in package's and a duplicate's too; their credit, licence and terms
    /// travel with them as their publisher gave them.
    pub builtin: Vec<String>,
}

/// The package `id` opened for the editor (`Command::SkinOpen`, both hosts' rule): a built-in package from the
/// compiled-in copy, else one of `installed` (the host's list, read when its storage opened and after each change),
/// with its manifest in canonical text (the core is the only reader of an imported package) and the pictures a frontend
/// loads of it.
///
/// # Errors
/// No package of that id is built in or imported.
pub fn opened(id: &str, installed: &[Listed]) -> Result<Opened, String> {
    // a built-in package's id is never a person's: the built-in one is the package of that id
    let l = skin::builtin_one(id)
        .or_else(|| installed.iter().find(|l| l.id() == id).cloned())
        .ok_or_else(|| format!("no skin `{id}` is built in or imported"))?;
    let theirs = builtin_pictures();
    Ok(Opened {
        manifest: l.package.to_json(),
        files: l.pictures.iter().map(|p| p.file.clone()).collect(),
        builtin: l
            .pictures
            .iter()
            .filter(|p| theirs.contains(&p.sha256))
            .map(|p| p.file.clone())
            .collect(),
    })
}

/// The imported package `f` saved with the manifest `text` an editor kept and nothing brought beside it
/// ([`saved_with`]).
///
/// # Errors
/// [`saved_with`]'s.
pub fn saved(f: &Folder, text: &str) -> Result<Folder, String> {
    saved_with(f, text, &Brought::default())
}

/// The imported package `f` saved with the manifest `text` an editor kept and the files the save brings (`brought`;
/// `Command::SkinSave`, both hosts' rule): its version one up from the imported one's, its manifest in canonical text,
/// its files the package's plus what the save brings ([`files_saved`]: a file the manifest no longer names is dropped),
/// a built-in picture's credit and terms as its publisher gave them ([`saved_copy`]'s rule); checked whole. Nothing is
/// written here: a host writes the result in place of the package.
///
/// # Errors
/// A text that is no manifest; another package's id; a built-in package's id (saved as a copy); a version other than
/// the imported package's (saved since the editor opened it); [`files_saved`]'s (a file missing, a file brought unnamed
/// or twice, a copy's file missing); a built-in picture's credit, licence or terms changed (on a duplicate they travel
/// with the picture); an error of the package's check (it is not saved while one remains).
pub fn saved_with(f: &Folder, text: &str, brought: &Brought) -> Result<Folder, String> {
    let mut p = Package::parse(text)?;
    let id = &f.package.id;
    if p.id != *id {
        return Err(format!("the manifest names `{}`, not `{id}`", p.id));
    }
    savable(id)?;
    if p.version != f.package.version {
        return Err(format!(
            "`{id}` was saved as version {} since this one, version {}, was opened: open it again",
            f.package.version, p.version
        ));
    }
    p.version = f.package.version.saturating_add(1);
    // the installed package's files with what the save brings, those the manifest names
    let files = files_saved(
        &f.files,
        &p,
        brought,
        id,
        "a picture is saved with the package that has it, or brought",
    )?;
    publishers_terms_kept(&p, &files)?;
    let out = Folder::new(p, files);
    let r = out.check();
    if !r.is_ok() {
        return Err(format!("`{id}` is not saved while it has errors: {}", r.why()));
    }
    Ok(out)
}

/// The files a save or a draft brings (`Command::SkinSave`'s, `Command::SkinSaveCopy`'s and `Command::SkinDraft`'s
/// `files`, both hosts' rule): each name and its bytes, read from base64.
///
/// # Errors
/// Bytes that are not base64; the message names the file.
pub fn brought(files: &[SkinFileBytes]) -> Result<Vec<(String, Vec<u8>)>, String> {
    files
        .iter()
        .map(|f| {
            ngfxe_bytes::base64::unbase64(&f.bytes)
                .map(|b| (f.name.clone(), b))
                .ok_or_else(|| format!("`{}`: its bytes are not base64", f.name))
        })
        .collect()
}

/// What a save or a draft brings beside its manifest (`Command::SkinSave`'s, `Command::SkinSaveCopy`'s and
/// `Command::SkinDraft`'s `files` and `copies`): new files or ones replacing the package's of their names, each with
/// its bytes, and copies, each a new name and the file whose bytes it holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Brought {
    /// The new or replacing files, each name and its bytes.
    pub files: Vec<(String, Vec<u8>)>,
    /// The copies, each a new name and the file it holds the bytes of.
    pub copies: Vec<SkinFileCopy>,
}

impl Brought {
    /// What a message brings: its files' bytes read from base64 ([`brought`]), its copies as they are.
    ///
    /// # Errors
    /// Bytes that are not base64; the message names the file.
    pub fn of(files: &[SkinFileBytes], copies: &[SkinFileCopy]) -> Result<Brought, String> {
        Ok(Brought {
            files: brought(files)?,
            copies: copies.to_vec(),
        })
    }
}

/// The files of a saved package (both hosts' rule): `base`, the package's own (the imported package's, or the one a
/// copy is made of), with what the save brings (a brought file replaces the package's of its name; a copy holds a file
/// of either under its name, also replacing the package's of that name), limited to those the manifest `p` names. Each
/// copy reads its file as the package and the brought files have it, before any copy is made or any unnamed file
/// dropped, so a copy of a file the same save drops holds its bytes. `id` and `whose` name the package and where a
/// picture comes from, for the message about a missing one.
///
/// # Errors
/// Nothing kept: a name brought twice (a file or a copy); a copy of a file neither the package nor the save holds; a
/// file or copy brought that the manifest does not name; a file the manifest names that neither holds.
pub fn files_saved(
    base: &BTreeMap<String, Vec<u8>>,
    p: &Package,
    brought: &Brought,
    id: &str,
    whose: &str,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut seen = BTreeSet::new();
    for n in brought
        .files
        .iter()
        .map(|(n, _)| n)
        .chain(brought.copies.iter().map(|c| &c.name))
    {
        if !seen.insert(n.as_str()) {
            return Err(format!(
                "`{n}` is brought twice: a file of a package has one name, and a name one file"
            ));
        }
    }
    let mut out = base.clone();
    for (n, bytes) in &brought.files {
        out.insert(n.clone(), bytes.clone());
    }
    let mut copies = Vec::new();
    for c in &brought.copies {
        let bytes = out.get(&c.from).cloned().ok_or_else(|| {
            format!(
                "`{}` is a copy of `{}`, which neither `{id}` nor the save holds",
                c.name, c.from
            )
        })?;
        copies.push((c.name.clone(), bytes));
    }
    out.extend(copies);
    let named = p.files();
    if let Some(n) = seen.iter().find(|n| !named.contains(*n)) {
        return Err(format!("`{n}` is brought, but the manifest names no file `{n}`"));
    }
    if let Some(n) = p.shipped().iter().find(|n| !out.contains_key(**n)) {
        return Err(format!("`{n}` is not in the package `{id}`: {whose}"));
    }
    Ok(named_files(&out, p))
}

/// The files of `files` the manifest `p` names.
fn named_files(files: &BTreeMap<String, Vec<u8>>, p: &Package) -> BTreeMap<String, Vec<u8>> {
    let named = p.files();
    files
        .iter()
        .filter(|(n, _)| named.contains(&n.as_str()))
        .map(|(n, b)| (n.clone(), b.clone()))
        .collect()
}

/// The package `source` saved as a copy with the manifest `text` an editor kept and nothing brought beside it
/// ([`saved_copy_with`]).
///
/// # Errors
/// [`saved_copy_with`]'s.
pub fn saved_copy(source: &Folder, text: &str, mine: &[&str], replace: bool) -> Result<Folder, String> {
    saved_copy_with(source, text, mine, replace, &Brought::default())
}

/// The package `source` saved as a copy with the manifest `text` an editor kept and the files the save brings
/// (`brought`; `Command::SkinSaveCopy`, both hosts' rule): under the manifest's id and title, the id held to the id
/// rules ([`id_for`]: one of the person's own `mine` replaced only with `replace`); its files `source`'s byte for byte
/// (a built-in package's held to the pictures it was built with by [`built_in`] first), plus what the save brings
/// ([`files_saved`]), with a built-in picture's publisher credit and terms unchanged; its version as the manifest gives
/// it; checked whole. Nothing is written here.
///
/// # Errors
/// A text that is no manifest; the id of the package it is copied from; an id the rules refuse (one of the person's own
/// without `replace`); [`files_saved`]'s; a built-in picture's credit, licence or terms changed; an error of the
/// package's check.
pub fn saved_copy_with(
    source: &Folder,
    text: &str,
    mine: &[&str],
    replace: bool,
    brought: &Brought,
) -> Result<Folder, String> {
    let p = Package::parse(text)?;
    let from = &source.package.id;
    if p.id == *from {
        return Err(format!(
            "`{from}` is the skin it is copied from: a copy needs an id of its own"
        ));
    }
    match id_for(&p.id, mine) {
        Ok(()) => {}
        Err(IdRefused::Mine(_)) if replace => {}
        Err(r) => return Err(r.words().to_owned()),
    }
    let files = files_saved(
        &source.files,
        &p,
        brought,
        from,
        "a copy takes its pictures from the package it is copied from, or brings them",
    )?;
    publishers_terms_kept(&p, &files)?;
    let id = p.id.clone();
    let out = Folder::new(p, files);
    let r = out.check();
    if !r.is_ok() {
        return Err(format!("`{id}` is not saved while it has errors: {}", r.why()));
    }
    Ok(out)
}

/// A new package of the person's own from the manifest `text` a page made and the files it brings (`brought`;
/// `Command::SkinNew`, both hosts' rule): under the manifest's id and title, the id held to the id rules ([`id_for`]:
/// never a built-in package's, never one of the person's own `mine`); its files those it brings that the manifest
/// names ([`files_saved`] from none); a built-in picture's publisher credit and terms unchanged; checked whole. Nothing
/// is written here.
///
/// # Errors
/// A text that is no manifest; an id the rules refuse; [`files_saved`]'s; a built-in picture's credit, licence or
/// terms changed; an error of the package's check.
pub fn made_new(text: &str, mine: &[&str], brought: &Brought) -> Result<Folder, String> {
    let p = Package::parse(text)?;
    id_for(&p.id, mine).map_err(|r| r.words().to_owned())?;
    let id = p.id.clone();
    let files = files_saved(
        &BTreeMap::new(),
        &p,
        brought,
        &id,
        "a new skin brings the pictures it names",
    )?;
    publishers_terms_kept(&p, &files)?;
    let out = Folder::new(p, files);
    let r = out.check();
    if !r.is_ok() {
        return Err(format!("`{id}` is not saved while it has errors: {}", r.why()));
    }
    Ok(out)
}

/// The rights a built-in package gives the picture of SHA-256 `sha`, if it is a built-in package's picture.
fn builtin_rights(builtin: &[Listed], sha: &str) -> Option<Rights> {
    builtin.iter().find_map(|l| {
        l.package.pictures().find_map(|(_, _, pic)| {
            l.picture(&pic.file)
                .is_some_and(|p| p.sha256 == sha)
                .then(|| pic.rights.clone())
        })
    })
}

/// Whether each view of `p` whose picture is a built-in package's (its bytes, `files`', those of a built-in picture)
/// keeps the rights the built-in manifest gives it: a publisher's credit, licence, terms and sources travel with the
/// picture and are not edited away.
///
/// # Errors
/// The first picture whose rights changed; the message names it.
fn publishers_terms_kept(p: &Package, files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let builtin = skin::builtin();
    for (_, _, pic) in p.pictures() {
        let Some(bytes) = files.get(&pic.file) else {
            continue;
        };
        let sha = ngfxe_digest::sha256_hex(bytes).to_string();
        if builtin_rights(&builtin, &sha).is_some_and(|r| r != pic.rights) {
            return Err(format!(
                "`{}` is a built-in package's picture: its credit, licence and terms travel with it as its publisher \
                 gave them",
                pic.file
            ));
        }
    }
    Ok(())
}

/// Whether the package `id` may be saved in place: never a built-in package (saved as a copy), checked before a host
/// reads the imported package of that id.
///
/// # Errors
/// A built-in package's id.
pub fn savable(id: &str) -> Result<(), String> {
    if skin::reserved(id) {
        return Err(format!(
            "`{id}` is a built-in skin: it is saved as a copy, under an id of your own"
        ));
    }
    Ok(())
}

/// The package `f` with the title `title`: its id and files as they are, its manifest in its canonical text.
#[must_use]
pub fn renamed(f: &Folder, title: &str) -> Folder {
    let id = f.package.id.clone();
    copy(f, &id, title)
}

/// The package as a `.ngfxe-skin` with every member stored (`ngfxe_skin::v5::Folder::to_stored_zip`) on both hosts: the
/// same package, the same bytes. Its pictures gain almost nothing from deflate, and a web module that writes no other
/// deflated archive then carries no compressor; `ngfxe skin pack` still deflates.
///
/// Only a package whose pictures may leave is exported (`ngfxe_skin::v5::Folder::check_to_export`): a press photograph
/// is a built-in package's picture, by its bytes ([`builtin_pictures`]: a built-in duplicate's, with its press terms);
/// any other picture, a person's own whatever terms are typed on it, needs a licence that allows redistribution, and
/// its sources. A package that may not be exported may still be opened, imported and used.
///
/// # Errors
/// Why the package is not exported (its id, then each picture's view and what it lacks), or the zip's.
pub fn export(f: &Folder) -> Result<Vec<u8>, String> {
    let r = f.check_to_export(&builtin_pictures());
    if !r.is_ok() {
        return Err(format!("{} is not exported: {}", f.package.id, r.why()));
    }
    f.to_stored_zip()
}

/// The SHA-256 of every built-in package's picture (each view's picture as built): the pictures an export takes for
/// press photographs.
#[must_use]
pub fn builtin_pictures() -> Vec<String> {
    skin::BUILTIN
        .iter()
        .flat_map(|b| b.pictures.iter())
        .map(|p| p.sha256.to_owned())
        .collect()
}

/// A draft's record (`draft.json`, [`draft_record`]'s) read: the package it edits, when it was kept, the document, the
/// editor's block and the copies. The only reader of a record, so a listed draft always opens.
struct Record {
    package: String,
    changed: u64,
    manifest: Value,
    editor: Option<Value>,
    copies: Vec<SkinFileCopy>,
}

impl Record {
    /// The record `text` of the draft `id`.
    ///
    /// # Errors
    /// What it lacks (a package, the time it was kept, a document that is a JSON object, or copies that read); the
    /// message names the draft.
    fn read(id: &str, text: &str) -> Result<Record, String> {
        let unread = |why: &str| format!("the draft {id} does not read: {why}");
        let v: Value = serde_json::from_str(text).map_err(|e| unread(&e.to_string()))?;
        let package = v
            .get("package")
            .and_then(Value::as_str)
            .ok_or_else(|| unread("no package"))?;
        let changed = v
            .get("changed")
            .and_then(Value::as_u64)
            .ok_or_else(|| unread("no time it was kept"))?;
        let manifest = v
            .get("manifest")
            .filter(|m| m.is_object())
            .ok_or_else(|| unread("no document"))?;
        let copies = match v.get("copies") {
            None => Vec::new(),
            Some(c) => serde_json::from_value(c.clone()).map_err(|e| unread(&format!("its copies: {e}")))?,
        };
        Ok(Record {
            package: package.to_owned(),
            changed,
            manifest: manifest.clone(),
            editor: v.get("editor").cloned(),
            copies,
        })
    }
}

/// The draft of folder `id` whose record is `text`, as the library lists it: `None` when the record does not read
/// ([`kept_draft`] refuses it). The title and the phones it fits are the document's (the package's id when it has no
/// title).
#[must_use]
pub fn draft_of(id: &str, text: &str) -> Option<SkinDraft> {
    let r = Record::read(id, text).ok()?;
    let title = r
        .manifest
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(&r.package)
        .to_owned();
    let fits = r
        .manifest
        .get("fits")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    Some(SkinDraft {
        id: id.to_owned(),
        package: r.package,
        title,
        fits,
        changed: r.changed,
    })
}

/// Whether `name` may be one of a draft's new pictures: a package's file name ([`file_name_ok`]), not its record's.
#[must_use]
pub fn draft_picture_ok(name: &str) -> bool {
    file_name_ok(name) && name != SKIN_DRAFT_FILE
}

/// Whether the draft `id` may be kept with new pictures named `names` (both hosts' rule): an id a draft may have (never
/// a built-in package's, which is edited as a copy under the copy's id), and each name a draft picture's
/// ([`draft_picture_ok`]).
///
/// # Errors
/// Why not.
pub fn keepable(id: &str, names: &[&str]) -> Result<(), String> {
    skin::removable(id)?;
    if skin::reserved(id) {
        return Err(format!(
            "`{id}` is a built-in skin: it is edited as a copy, its draft kept under the copy's id"
        ));
    }
    if let Some(n) = names.iter().find(|n| !draft_picture_ok(n)) {
        return Err(format!(
            "`{n}` cannot be a draft's picture: a file's name, of letters, digits, `.`, `_` and `-`"
        ));
    }
    Ok(())
}

/// The record (`draft.json`) of a draft of `package`, kept at `changed` (milliseconds since 1970): the document
/// `manifest` (the manifest's JSON as the editor holds it, unchecked: checking is a save's job) and the editor's block
/// `editor` (any JSON, stored as given and never read here: [`draft_of`] reads only the package, the time, and the
/// document's title and phones).
///
/// # Errors
/// A package id no package may have; a document that is not a JSON object; an editor block that is not JSON.
pub fn draft_record(package: &str, changed: u64, manifest: &str, editor: Option<&str>) -> Result<String, String> {
    if !name_ok(package, MAX_ID) {
        return Err(format!("a draft edits a skin: `{package}` is no skin's id"));
    }
    let doc: Value = serde_json::from_str(manifest).map_err(|e| format!("the draft's document is not JSON: {e}"))?;
    if !doc.is_object() {
        return Err("the draft's document is not a manifest: a manifest is a JSON object".to_owned());
    }
    let mut v = json!({ "package": package, "changed": changed, "manifest": doc });
    if let Some(e) = editor {
        let block: Value = serde_json::from_str(e).map_err(|e| format!("the draft's editor block is not JSON: {e}"))?;
        v["editor"] = block;
    }
    Ok(v.to_string())
}

/// A draft's record from a keep's fields (`Command::SkinDraft`'s `keep`, both hosts' rule): [`draft_record`] of the
/// package it edits and its document, each reported where missing, with its copies (`copies`, each name a draft
/// picture's, [`draft_picture_ok`]), kept as a save takes them.
///
/// # Errors
/// No package, no document, a copy's name or file no draft picture may have, or [`draft_record`]'s.
pub fn keep_record(
    package: Option<&str>,
    manifest: Option<&str>,
    editor: Option<&str>,
    changed: u64,
    copies: &[SkinFileCopy],
) -> Result<String, String> {
    let package = package.ok_or("a draft is kept with the id of the package it edits")?;
    let manifest = manifest.ok_or("a draft is kept with its document, the manifest as the editor holds it")?;
    let record = draft_record(package, changed, manifest, editor)?;
    if copies.is_empty() {
        return Ok(record);
    }
    if let Some(n) = copies
        .iter()
        .flat_map(|c| [c.name.as_str(), c.from.as_str()])
        .find(|n| !draft_picture_ok(n))
    {
        return Err(format!(
            "`{n}` cannot be a draft's picture: a file's name, of letters, digits, `.`, `_` and `-`"
        ));
    }
    let mut v: Value = serde_json::from_str(&record).map_err(|e| e.to_string())?;
    v["copies"] = Value::Array(
        copies
            .iter()
            .map(|c| json!({ "name": c.name, "from": c.from }))
            .collect(),
    );
    Ok(v.to_string())
}

/// The draft of folder `id` read back from its record `text` (`draft.json`, [`draft_record`]'s) and its new pictures,
/// `files`.
///
/// # Errors
/// A record that does not read; the message names the draft.
pub fn kept_draft(id: &str, text: &str, files: Vec<String>) -> Result<SkinDraftDoc, String> {
    let r = Record::read(id, text)?;
    Ok(SkinDraftDoc {
        id: id.to_owned(),
        package: r.package,
        changed: r.changed,
        manifest: r.manifest.to_string(),
        editor: r.editor.as_ref().map(Value::to_string),
        files,
        copies: r.copies,
    })
}

/// Why a duplicate was not saved, and whether the id is one of the person's own packages' (asked again with *Replace*,
/// it is replaced).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    /// Why.
    pub words: String,
    /// The id is one of the person's own packages'.
    pub mine: bool,
}

/// The package `source` duplicated as one of the person's own under `id` and `title` ([`copy`]), the id held to the id
/// rules ([`id_for`]): one of the person's own replaced only with `replace`.
///
/// # Errors
/// Why not ([`Refusal`]).
pub fn duplicate(source: &Folder, id: &str, title: &str, mine: &[&str], replace: bool) -> Result<Folder, Refusal> {
    match id_for(id, mine) {
        Ok(()) => {}
        Err(IdRefused::Mine(_)) if replace => {}
        Err(IdRefused::Mine(words)) => return Err(Refusal { words, mine: true }),
        Err(r) => {
            return Err(Refusal {
                words: r.words().to_owned(),
                mine: false,
            });
        }
    }
    Ok(copy(source, id, title))
}

/// The built-in package `id` whole from a copy of the page's files (`page_file`, asked for each shipped file by its
/// path beside the page, `/skins/<id>/<file>`): the desktop's, whose page is embedded, then held to the pictures it was
/// built with, as [`built_in`] holds a page's.
///
/// # Errors
/// As [`built_in`]'s, or a file missing from the copy.
pub fn built_in_by(id: &str, page_file: impl Fn(&str) -> Option<Vec<u8>>) -> Result<Folder, String> {
    let l = skin::builtin_one(id).ok_or_else(|| format!("{id} is no built-in skin"))?;
    let mut files = Vec::new();
    for n in l.package.shipped() {
        let bytes = page_file(&format!("/{SKINS}/{id}/{n}"))
            .ok_or_else(|| format!("{n} of the built-in skin {id} is missing"))?;
        files.push((n.to_owned(), bytes));
    }
    built_in(id, files)
}

/// The library a page lists ([`SkinLibrary`]): the built-in packages, then the person's own (`installed`, a host's
/// list: those it uses, then those it cannot, each with why) except those whose id a built-in package has taken
/// (reported in the notices instead, [`skin::hidden`]), the drafts and the bytes `used`. `running` is the host's to
/// fill: the running phone's looks fitted again ([`running_skins`]).
#[must_use]
pub fn library(installed: &Installed, drafts: &[SkinDraft], used: u64) -> SkinLibrary {
    let packages = skin::builtin()
        .iter()
        .map(|l| package_of(l, true))
        .chain(
            installed
                .packages
                .iter()
                .filter(|l| !skin::reserved(l.id()))
                .map(|l| package_of(l, false)),
        )
        .chain(
            installed
                .unusable
                .iter()
                .filter(|u| !skin::reserved(&u.id))
                .map(|u| SkinPackage {
                    id: u.id.clone(),
                    title: u.id.clone(),
                    findings: vec![u.why.clone()],
                    ..SkinPackage::default()
                }),
        )
        .collect();
    SkinLibrary {
        packages,
        drafts: drafts.to_vec(),
        used,
        notices: skin::hidden(installed),
        running: None,
    }
}

/// A look's front view: its first of side front (on a phone of several poses, its first pose's); none for a look
/// without pictures.
fn front_of(look: &ngfxe_skin::v5::Look) -> Option<&ngfxe_skin::v5::View> {
    look.views().iter().find(|v| v.side == Side::Front)
}

/// The colour a package's phone's glass has with its light off, on the first phone the package names whose main display
/// is monochrome; `None` for colour displays and for a package that names no phone.
fn unlit_ground(p: &Package) -> Option<[u8; 3]> {
    ngfxe_catalogue::CATALOGUE
        .products()
        .filter(|product| p.fits.iter().any(|d| d == product.designator))
        .find_map(|product| {
            let face = crate::face::catalogue_face(product.boards.first()?.id).ok()?;
            face.glass.map(|glass| glass.unlit.ground)
        })
}

/// A package as the library lists it: a listed package checks, so its findings are none.
fn package_of(l: &Listed, built_in: bool) -> SkinPackage {
    let p = &l.package;
    let ground = unlit_ground(p);
    SkinPackage {
        id: p.id.clone(),
        title: p.title.clone(),
        built_in,
        skins: p
            .looks
            .iter()
            .map(|look| SkinEntry {
                id: look.id.clone(),
                title: look.title.clone(),
                kind: match look.kind {
                    Kind::Picture { .. } => SkinKind::Picture,
                    Kind::Generic { .. } => SkinKind::Generic,
                    Kind::Model { .. } => SkinKind::Model,
                },
                swatch: look.swatch.map(|c| c.0),
                front: front_of(look).map(|v| v.picture.file.clone()),
                frame: front_of(look).map(|v| v.frame),
                glass: front_of(look)
                    .and_then(|v| v.screens.iter().find(|s| s.display == "main"))
                    .zip(ground)
                    .map(|(s, ground)| SkinGlass { screen: s.rect, ground }),
            })
            .collect(),
        fits: p.fits.clone(),
        description: p.description.clone(),
        findings: Vec::new(),
        files: p.shipped().into_iter().map(str::to_owned).collect(),
        front: p
            .looks
            .iter()
            .flat_map(|look| look.views())
            .find(|v| v.side == Side::Front)
            .map(|v| v.picture.file.clone()),
        pictures: Some(pictures_of(p)).filter(|v| !v.is_empty()),
    }
}

/// A package's pictures' credits, each once, in its order: its picture looks' views' (a view's own, then its lights'),
/// then its models'.
fn pictures_of(p: &Package) -> Vec<PictureCredit> {
    let views = p.pictures().map(|(_, _, pic)| &pic.rights);
    let models = p.looks.iter().filter_map(|look| match &look.kind {
        Kind::Model { model, .. } => Some(&model.rights),
        Kind::Picture { .. } | Kind::Generic { .. } => None,
    });
    let mut out: Vec<PictureCredit> = Vec::new();
    for r in views.chain(models) {
        let credit = PictureCredit {
            credit: r.credit.clone(),
            licence: r.licence.clone(),
            terms: r.terms.clone(),
            sources: r
                .sources
                .iter()
                .map(|s| PictureSource {
                    url: s.url.clone(),
                    archive: s.archive.clone(),
                })
                .collect(),
        };
        if !out.contains(&credit) {
            out.push(credit);
        }
    }
    out
}

/// The looks a running phone of the board `board_id` is offered with the imported packages `installed` (the face's
/// list, both hosts' rule: [`skin::fitting`]): what its picker shows after the library changed. `None` for a board the
/// catalogue lacks.
#[must_use]
pub fn running_skins(board_id: &str, installed: &[Listed]) -> Option<Vec<FaceSkin>> {
    let f = crate::face::catalogue_face(board_id).ok()?;
    Some(skin::fitting(&skin::device_of(&f), &skin::builtin(), installed))
}

/// The library over a [`Storage`]: the browser's (`web::skins`), and memory's in the tests.
pub mod stored {
    use std::collections::BTreeMap;

    use super::{Folder, MANIFEST, SKIN_DRAFT_FILE, SKIN_DRAFTS, SKINS, SkinDraft, SkinDraftDoc, Storage};
    use crate::skin::{self, Installed};

    /// Makes `contents` (each name and its bytes, the record first: a package's manifest, a draft's `draft.json`) the
    /// whole of the folder `dir`: written into a fresh folder beside it (`.<name>.new`, a name no package or draft can
    /// have), then swapped in, each file moved over its namesake ([`Storage::rename`]), the record last, and anything
    /// `dir` held that `contents` lacks removed. A failed write leaves `dir` as it was and removes the fresh folder
    /// (storage running out mid-way leaves the previous package or draft whole).
    ///
    /// # Errors
    /// The storage's.
    pub(crate) async fn staged<S: Storage>(store: &S, dir: &str, contents: &[(&str, &[u8])]) -> Result<(), String> {
        let (parent, name) = dir.rsplit_once('/').ok_or_else(|| format!("{dir}: no folder"))?;
        let fresh = format!("{parent}/.{name}.new");
        store.remove(&fresh).await?;
        for (n, bytes) in contents {
            if let Err(e) = store.write(&format!("{fresh}/{n}"), bytes).await {
                let _ = store.remove(&fresh).await;
                return Err(e);
            }
        }
        for (n, _) in contents.iter().skip(1).chain(contents.first()) {
            store.rename(&format!("{fresh}/{n}"), &format!("{dir}/{n}")).await?;
        }
        for f in store.walk(dir).await? {
            if !contents.iter().any(|(n, _)| *n == f) {
                store.remove(&format!("{dir}/{f}")).await?;
            }
        }
        store.remove(&fresh).await
    }

    /// The imported packages in id order ([`Installed`]): every folder read whole and checked; a package of another
    /// format or that fails its check is listed among those it cannot use, with why (never `staged`'s fresh folder).
    pub async fn load<S: Storage>(store: &S) -> Installed {
        let mut names: Vec<String> = store
            .list(SKINS)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(n, dir)| (dir && !n.starts_with('.')).then_some(n))
            .collect();
        names.sort();
        let mut folders = Vec::new();
        for name in names {
            let dir = format!("{SKINS}/{name}");
            let mut files = Vec::new();
            for f in store.walk(&dir).await.unwrap_or_default() {
                if let Ok(Some(bytes)) = store.read(&format!("{dir}/{f}")).await {
                    files.push((f, bytes));
                }
            }
            folders.push((name, files));
        }
        Installed::of(folders)
    }

    /// Checks a package and writes it whole into `skins/<id>/` (`staged`), replacing one of the same id; returns what
    /// it became. A failed write leaves the previous package as it was.
    ///
    /// # Errors
    /// Why it was refused: invalid, a built-in package's id, or the storage's.
    pub async fn install<S: Storage>(store: &S, f: &Folder) -> Result<String, String> {
        let p = &f.package;
        skin::admit(f)?;
        let dir = format!("{SKINS}/{}", p.id);
        let replaced = store.exists(&format!("{dir}/{MANIFEST}")).await;
        staged(store, &dir, &f.contents()).await?;
        Ok(format!(
            "imported \u{201c}{}\u{201d}{}",
            p.title,
            if replaced { ", replacing the one before" } else { "" }
        ))
    }

    /// Removes the installed package `id` and its draft.
    ///
    /// # Errors
    /// An id no package may have, or the storage's.
    pub async fn remove<S: Storage>(store: &S, id: &str) -> Result<(), String> {
        skin::removable(id)?;
        store.remove(&format!("{SKINS}/{id}")).await?;
        store.remove(&format!("{SKIN_DRAFTS}/{id}")).await
    }

    /// The imported package `id` read back whole: its manifest's text as imported and every file of its folder.
    ///
    /// # Errors
    /// No such package, one that does not read, or the storage's.
    pub async fn read<S: Storage>(store: &S, id: &str) -> Result<Folder, String> {
        skin::removable(id)?;
        let dir = format!("{SKINS}/{id}");
        let text = store
            .read(&format!("{dir}/{MANIFEST}"))
            .await?
            .ok_or_else(|| format!("no imported skin {id}"))?;
        let text = String::from_utf8(text).map_err(|_| format!("the skin {id}'s manifest is not text"))?;
        let mut files = BTreeMap::new();
        for name in store.walk(&dir).await? {
            if name == MANIFEST {
                continue;
            }
            if let Some(bytes) = store.read(&format!("{dir}/{name}")).await? {
                files.insert(name, bytes);
            }
        }
        Folder::from_parts(&text, files)
    }

    /// The drafts in id order: every folder of `skin-drafts/` whose record reads (never `staged`'s fresh folder).
    pub async fn drafts<S: Storage>(store: &S) -> Vec<SkinDraft> {
        let mut out = Vec::new();
        for (name, dir) in store.list(SKIN_DRAFTS).await.unwrap_or_default() {
            if !dir || name.starts_with('.') {
                continue;
            }
            let Ok(Some(bytes)) = store.read(&format!("{SKIN_DRAFTS}/{name}/{SKIN_DRAFT_FILE}")).await else {
                continue;
            };
            out.extend(super::draft_of(&name, &String::from_utf8_lossy(&bytes)));
        }
        out
    }

    /// The imported package `id` saved with the manifest `text` an editor kept ([`super::saved`]), written in its place
    /// and its draft deleted; returns its new version.
    ///
    /// # Errors
    /// Why it was not saved ([`super::savable`], no imported package of that id, [`super::saved`]), or the storage's.
    pub async fn save<S: Storage>(store: &S, id: &str, text: &str, brought: &super::Brought) -> Result<u32, String> {
        super::savable(id)?;
        let f = super::saved_with(&read(store, id).await?, text, brought)?;
        install(store, &f).await?;
        discard(store, id).await?;
        Ok(f.package.version)
    }

    /// The package `from` saved as a copy with the manifest `text` an editor kept ([`super::saved_copy`]): a built-in
    /// package from the files a page sends beside the command (`page_files`, held to its manifest:
    /// [`super::built_in`]), else the imported package; written under the copy's id, the draft under that id deleted.
    /// Returns the copy's id and version.
    ///
    /// # Errors
    /// Why it was not saved ([`super::built_in`]'s, no imported package of that id, [`super::saved_copy`]'s), or the
    /// storage's.
    pub async fn save_copy<S: Storage>(
        store: &S,
        from: &str,
        page_files: Vec<(String, Vec<u8>)>,
        text: &str,
        (replace, brought): (bool, &super::Brought),
    ) -> Result<(String, u32), String> {
        let source = if skin::reserved(from) {
            super::built_in(from, page_files)?
        } else {
            read(store, from).await?
        };
        let installed = load(store).await;
        let f = super::saved_copy_with(&source, text, &installed.ids(), replace, brought)?;
        install(store, &f).await?;
        discard(store, &f.package.id).await?;
        Ok((f.package.id.clone(), f.package.version))
    }

    /// A new package of the person's own made from the manifest `text` a page made and the files it brings
    /// ([`super::made_new`]), written under its id. Returns its id and version.
    ///
    /// # Errors
    /// Why it was not made ([`super::made_new`]'s), or the storage's.
    pub async fn make_new<S: Storage>(
        store: &S,
        text: &str,
        brought: &super::Brought,
    ) -> Result<(String, u32), String> {
        let installed = load(store).await;
        let f = super::made_new(text, &installed.ids(), brought)?;
        install(store, &f).await?;
        Ok((f.package.id.clone(), f.package.version))
    }

    /// Discards the draft `id`.
    ///
    /// # Errors
    /// An id no draft may have, or the storage's.
    pub async fn discard<S: Storage>(store: &S, id: &str) -> Result<(), String> {
        skin::removable(id)?;
        store.remove(&format!("{SKIN_DRAFTS}/{id}")).await
    }

    /// Keeps the draft `id`: its record (`draft.json`, [`super::draft_record`]) and its new pictures (each name and
    /// bytes, [`super::draft_picture_ok`]), written whole into `skin-drafts/<id>/` in place of what it held (`staged`:
    /// a picture it no longer has is deleted; a failed write leaves the draft as it was).
    ///
    /// # Errors
    /// Why it may not be kept ([`super::keepable`]), or the storage's.
    pub async fn keep_draft<S: Storage>(
        store: &S,
        id: &str,
        record: &str,
        pictures: &[(String, Vec<u8>)],
    ) -> Result<(), String> {
        let names: Vec<&str> = pictures.iter().map(|(n, _)| n.as_str()).collect();
        super::keepable(id, &names)?;
        let mut contents: Vec<(&str, &[u8])> = vec![(SKIN_DRAFT_FILE, record.as_bytes())];
        contents.extend(pictures.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
        staged(store, &format!("{SKIN_DRAFTS}/{id}"), &contents).await
    }

    /// The draft `id` read back ([`super::kept_draft`]): its record and the names of its new pictures.
    ///
    /// # Errors
    /// An id no draft may have, no such draft, a record that does not read, or the storage's.
    pub async fn read_draft<S: Storage>(store: &S, id: &str) -> Result<SkinDraftDoc, String> {
        skin::removable(id)?;
        let dir = format!("{SKIN_DRAFTS}/{id}");
        let text = store
            .read(&format!("{dir}/{SKIN_DRAFT_FILE}"))
            .await?
            .ok_or_else(|| format!("no skin draft {id}"))?;
        let files = store
            .walk(&dir)
            .await?
            .into_iter()
            .filter(|f| f != SKIN_DRAFT_FILE)
            .collect();
        super::kept_draft(id, &String::from_utf8_lossy(&text), files)
    }

    /// A new picture of the draft `id`: its bytes.
    ///
    /// # Errors
    /// An id no draft may have, a name no draft's picture has, no such picture, or the storage's.
    pub async fn draft_picture<S: Storage>(store: &S, id: &str, file: &str) -> Result<Vec<u8>, String> {
        skin::removable(id)?;
        let missing = || format!("{file} is not a picture of the skin draft {id}");
        if !super::draft_picture_ok(file) {
            return Err(missing());
        }
        store
            .read(&format!("{SKIN_DRAFTS}/{id}/{file}"))
            .await?
            .ok_or_else(missing)
    }

    /// The bytes the packages and drafts take: each file's size as the storage knows it ([`Storage::size`]), no file
    /// read where the storage can tell.
    pub async fn used<S: Storage>(store: &S) -> u64 {
        let mut n = 0u64;
        for top in [SKINS, SKIN_DRAFTS] {
            for f in store.walk(top).await.unwrap_or_default() {
                if let Ok(Some(size)) = store.size(&format!("{top}/{f}")).await {
                    n = n.saturating_add(size);
                }
            }
        }
        n
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::storage::MemoryStorage;

    /// Runs a future that never waits (a [`MemoryStorage`]'s) to its end.
    fn now<F: Future>(f: F) -> F::Output {
        let mut f = core::pin::pin!(f);
        let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
        match f.as_mut().poll(&mut cx) {
            core::task::Poll::Ready(v) => v,
            core::task::Poll::Pending => panic!("a memory storage's future waited"),
        }
    }

    /// A built-in package with pictures: the first whose looks have views.
    pub(crate) fn photo_builtin() -> &'static skin::Builtin {
        skin::BUILTIN
            .iter()
            .find(|b| !b.pictures.is_empty())
            .expect("a built-in package with pictures")
    }

    /// The files a page has beside it for the built-in package `id`: what it ships, read from the assets.
    pub(crate) fn shipped_files(id: &str) -> Vec<(String, Vec<u8>)> {
        let l = skin::builtin_one(id).unwrap();
        let dir = ngfxe_testkit::corpus::repo_root()
            .join("modules/ngfxe-assets/skins")
            .join(id);
        l.package
            .shipped()
            .into_iter()
            .map(|n| (n.to_owned(), ngfxe_testkit::files::read(&dir.join(n)).unwrap()))
            .collect()
    }

    /// A duplicate of the built-in package with pictures, as the person's own package `id`.
    pub(crate) fn my_copy(id: &str) -> Folder {
        copy_of(photo_builtin().id, id)
    }

    /// A duplicate of the built-in package `source`, as the person's own package `id`.
    fn copy_of(source: &str, id: &str) -> Folder {
        copy(&built_in(source, shipped_files(source)).unwrap(), id, "My copy")
    }

    /// A folder as a host lists it.
    fn listed(f: &Folder) -> Listed {
        Listed::of(f)
    }

    /// A draft's record as the editor keeps it.
    pub(crate) const DRAFT: &str = "{\"package\": \"my-copy\", \"changed\": 1763200000000, \"manifest\": {\"title\": \
                                    \"My copy\", \"fits\": [\"AB-12\"]}}";

    #[test]
    fn an_installed_package_exports_deletes_imports_and_exports_to_the_same_bytes() {
        let store = MemoryStorage::new();
        now(stored::install(&store, &my_copy("my-copy"))).unwrap();
        let first = export(&now(stored::read(&store, "my-copy")).unwrap()).unwrap();
        now(stored::remove(&store, "my-copy")).unwrap();
        assert_eq!(now(stored::load(&store)), Installed::default(), "deleted");
        let (back, _) = Folder::from_zip(&first).unwrap();
        now(stored::install(&store, &back)).unwrap();
        let again = export(&now(stored::read(&store, "my-copy")).unwrap()).unwrap();
        assert_eq!(first, again, "the same package, the same bytes");
        // stored, every member as it is: the manifest's text whole in the archive
        assert_eq!(first, back.to_stored_zip().unwrap());
        assert!(
            first.windows(back.text.len()).any(|w| w == back.text.as_bytes()),
            "stored"
        );
    }

    #[test]
    fn a_duplicated_built_in_package_keeps_its_pictures_bytes() {
        let b = photo_builtin();
        let given = shipped_files(b.id);
        let store = MemoryStorage::new();
        now(stored::install(&store, &my_copy("my-copy"))).unwrap();
        let zip = export(&now(stored::read(&store, "my-copy")).unwrap()).unwrap();
        let (out, _) = Folder::from_zip(&zip).unwrap();
        assert_eq!(out.package.id, "my-copy");
        assert_eq!(out.package.title, "My copy");
        for (name, bytes) in &given {
            assert_eq!(
                out.files.get(name),
                Some(bytes),
                "{name}: the built-in picture's bytes, unchanged"
            );
        }
        // a picture that is not the built-in one refuses the duplicate, naming it
        let mut bad = given.clone();
        let (name, bytes) = bad
            .iter_mut()
            .find(|(n, _)| b.pictures.iter().any(|p| p.file == n.as_str()))
            .unwrap();
        bytes.push(0);
        let name = name.clone();
        let why = built_in(b.id, bad).unwrap_err();
        assert!(why.contains(name.as_str()), "{why}");
        // and one missing too
        let missing = given[1..].to_vec();
        let why = built_in(b.id, missing).unwrap_err();
        assert!(why.contains(given[0].0.as_str()), "{why}");
    }

    /// `f` with its first view's picture made its own: one byte more, so no longer a built-in package's picture, with
    /// the press credit and terms the duplicate gave it and no licence.
    fn own_picture(f: &Folder) -> Folder {
        let file = f.package.looks[0].views()[0].picture.file.clone();
        let mut files = f.files.clone();
        files.get_mut(&file).expect("its picture").push(0);
        Folder::new(f.package.clone(), files)
    }

    #[test]
    fn export_holds_a_persons_own_picture_to_a_licence_and_a_built_in_duplicate_to_its_bytes() {
        // a built-in duplicate: its pictures a built-in package's, by their bytes — exported as before, byte for byte
        let dup = my_copy("my-copy");
        assert_eq!(export(&dup).unwrap(), dup.to_stored_zip().unwrap());
        // its own picture with press terms typed on it and no licence: imported and run, but not exported, its picture
        // named
        let own = own_picture(&dup);
        assert!(own.check().is_ok(), "it installs: {:?}", own.check().errors);
        let file = own.package.looks[0].views()[0].picture.file.clone();
        let e = export(&own).unwrap_err();
        assert!(e.starts_with("my-copy is not exported: "), "{e}");
        assert!(e.contains(&file), "{e}");
        // given a licence that allows its redistribution (its sources the duplicate's): exported
        let mut p = own.package.clone();
        let views = p.looks[0].views_mut().unwrap();
        views[0].picture.rights.licence = Some("CC-BY-4.0".to_owned());
        let licensed = Folder::new(p, own.files.clone());
        assert!(export(&licensed).is_ok(), "{:?}", export(&licensed));
    }

    #[test]
    fn every_built_in_package_exports_as_it_ships() {
        // read from the files its page has beside it: its pictures, press ones included, by their bytes, each with its
        // credit, licence and sources as built
        for b in skin::BUILTIN {
            let f = built_in(b.id, shipped_files(b.id)).unwrap();
            assert_eq!(export(&f), f.to_stored_zip(), "{}", b.id);
        }
    }

    #[test]
    fn a_new_id_is_refused_when_reserved_and_asks_when_mine() {
        let builtin = skin::BUILTIN[0].id;
        assert!(matches!(id_for(builtin, &[]), Err(IdRefused::Reserved(w)) if w.contains(builtin)));
        assert!(matches!(id_for("Not An Id", &[]), Err(IdRefused::Invalid(_))));
        assert!(matches!(id_for("my-copy", &["my-copy"]), Err(IdRefused::Mine(w)) if w.contains("my-copy")));
        assert_eq!(id_for("my-copy", &["other"]), Ok(()));
        assert_eq!(offered_id(builtin, &[]), format!("{builtin}-copy"));
        let taken = format!("{builtin}-copy");
        assert_eq!(offered_id(builtin, &[taken.as_str()]), format!("{builtin}-copy-2"));
    }

    #[test]
    fn deleting_a_package_takes_its_draft() {
        let store = MemoryStorage::new();
        now(stored::install(&store, &my_copy("my-copy"))).unwrap();
        store.put(
            &format!("{SKIN_DRAFTS}/my-copy/{SKIN_DRAFT_FILE}"),
            DRAFT.as_bytes().to_vec(),
        );
        assert_eq!(now(stored::drafts(&store)).len(), 1);
        now(stored::remove(&store, "my-copy")).unwrap();
        assert!(now(stored::drafts(&store)).is_empty(), "its draft went with it");
    }

    #[test]
    fn drafts_are_listed_and_discarded() {
        let store = MemoryStorage::new();
        store.put(
            &format!("{SKIN_DRAFTS}/my-copy/{SKIN_DRAFT_FILE}"),
            DRAFT.as_bytes().to_vec(),
        );
        store.put(&format!("{SKIN_DRAFTS}/my-copy/front.png"), vec![1, 2, 3]);
        store.put(&format!("{SKIN_DRAFTS}/broken/{SKIN_DRAFT_FILE}"), b"not json".to_vec());
        // a record with no document: neither listed nor read back
        let no_doc = br#"{"package": "no-doc", "changed": 1}"#;
        store.put(&format!("{SKIN_DRAFTS}/no-doc/{SKIN_DRAFT_FILE}"), no_doc.to_vec());
        assert!(
            now(stored::read_draft(&store, "no-doc"))
                .is_err_and(|e| e == "the draft no-doc does not read: no document")
        );
        let d = now(stored::drafts(&store));
        assert_eq!(
            d,
            [SkinDraft {
                id: "my-copy".to_owned(),
                package: "my-copy".to_owned(),
                title: "My copy".to_owned(),
                fits: vec!["AB-12".to_owned()],
                changed: 1_763_200_000_000,
            }],
            "the one that reads"
        );
        assert!(now(stored::used(&store)) >= DRAFT.len() as u64 + 3);
        now(stored::discard(&store, "my-copy")).unwrap();
        assert!(
            !store
                .paths()
                .iter()
                .any(|p| p.starts_with(&format!("{SKIN_DRAFTS}/my-copy/")))
        );
        assert!(now(stored::discard(&store, "../skins")).is_err(), "never a path");
    }

    #[test]
    fn a_package_opens_as_its_manifests_canonical_text_built_in_or_installed_and_an_unknown_id_is_said() {
        // a built-in package: the copy compiled in, in its canonical text, the pictures the page has beside it
        let b = skin::BUILTIN.first().expect("a built-in package");
        let o = opened(b.id, &[]).unwrap();
        assert_eq!(o.manifest, b.manifest);
        let pictures: Vec<&str> = b.pictures.iter().map(|p| p.file).collect();
        assert_eq!(o.files, pictures);
        // one of the person's own, from the installed list
        let mine = listed(&my_copy("my-copy"));
        let o = opened("my-copy", std::slice::from_ref(&mine)).unwrap();
        assert_eq!(Package::parse(&o.manifest).unwrap(), mine.package);
        assert_eq!(o.manifest, mine.package.to_json());
        // a built-in id the person's list holds too: the built-in package (the library hides the other)
        let mut shadow = mine.clone();
        shadow.package.id = b.id.to_owned();
        assert_eq!(opened(b.id, &[shadow]).unwrap().manifest, b.manifest);
        // none of that id: said, naming it
        let e = opened("no-such-skin", &[mine]).unwrap_err();
        assert!(e.contains("`no-such-skin`"), "{e}");
    }

    /// `f`'s manifest with `edit` applied, as an editor would send it.
    fn edited(f: &Folder, edit: impl FnOnce(&mut Value)) -> String {
        let mut v: Value = serde_json::from_str(&f.package.to_json()).unwrap();
        edit(&mut v);
        v.to_string()
    }

    #[test]
    fn a_save_goes_a_version_up_keeping_its_pictures_and_refuses_in_words() {
        let store = MemoryStorage::new();
        now(stored::install(&store, &my_copy("my-copy"))).unwrap();
        let mine = now(stored::read(&store, "my-copy")).unwrap();
        // the title changed: saved as version 2, its pictures the installed package's bytes
        let text = edited(&mine, |v| v["title"] = "Silver".into());
        let s = saved(&mine, &text).unwrap();
        assert_eq!(
            (s.package.title.as_str(), s.package.version),
            ("Silver", mine.package.version + 1)
        );
        assert_eq!(s.files, mine.files);
        now(stored::install(&store, &s)).unwrap();
        let back = now(stored::read(&store, "my-copy")).unwrap();
        let v = mine.package.version;
        assert_eq!(back.package.version, v + 1);
        // the same edit sent again, of the version it was opened at: saved since, refused
        let e = saved(&back, &text).unwrap_err();
        let since = format!("was saved as version {} since this one, version {v}, was opened", v + 1);
        assert!(e.contains(&since), "{e}");
        // an error remaining: refused, its words the check's
        let name = back.package.looks[0].views()[0].keys[0].key.clone();
        let bad = edited(&back, |v| {
            v["looks"][0]["views"][0]["keys"][0]["outline"] = serde_json::json!([[0, 0], [3, 0], [3, 3], [0, 3]]);
        });
        let e = saved(&back, &bad).unwrap_err();
        assert!(e.starts_with("`my-copy` is not saved while it has errors: "), "{e}");
        assert!(e.contains(&format!("`{name}`")), "{e}");
        // a picture the package has not
        let lost = edited(&back, |v| {
            v["looks"][0]["views"][0]["picture"]["file"] = "elsewhere.webp".into()
        });
        let e = saved(&back, &lost).unwrap_err();
        assert!(e.contains("`elsewhere.webp` is not in the package `my-copy`"), "{e}");
        // another package's id
        let other = edited(&back, |v| v["id"] = "someone-else".into());
        assert!(
            saved(&back, &other)
                .unwrap_err()
                .contains("names `someone-else`, not `my-copy`")
        );
        // a built-in package: saved as a copy
        let b = photo_builtin();
        let builtin = built_in(b.id, shipped_files(b.id)).unwrap();
        let e = saved(&builtin, &builtin.text).unwrap_err();
        assert!(e.contains("is a built-in skin: it is saved as a copy"), "{e}");
    }

    /// The package's first view's picture, by file name, and that picture with one pixel changed: the same size, other
    /// bytes (a picture the editor replaced).
    fn first_picture(f: &Folder) -> (String, Vec<u8>) {
        let name = f.package.looks[0].views()[0].picture.file.clone();
        let mut p = ngfxe_skin::picture::decode_webp(&f.files[&name]).unwrap();
        p.rgb[0] ^= 0xff;
        (name, ngfxe_skin::picture::encode_webp(&p).unwrap())
    }

    fn brought(files: &[(&str, &[u8])], copies: &[(&str, &str)]) -> Brought {
        Brought {
            files: files.iter().map(|(n, b)| ((*n).to_owned(), b.to_vec())).collect(),
            copies: copies
                .iter()
                .map(|(n, f)| SkinFileCopy {
                    name: (*n).to_owned(),
                    from: (*f).to_owned(),
                })
                .collect(),
        }
    }

    /// A save takes the files it brings: a picture replaced under its own name, a new picture under a new name (the
    /// file it replaces in the manifest dropped), a copy under a new name; each checked whole, its version one up.
    #[test]
    fn a_save_takes_new_replaced_and_copied_pictures_and_leaves_out_what_is_no_longer_named() {
        let mine = my_copy("my-copy");
        let (name, other) = first_picture(&mine);
        // replaced under its own name: the file's bytes the save's
        let text = edited(&mine, |_| {});
        let s = saved_with(&mine, &text, &brought(&[(&name, &other)], &[])).unwrap();
        assert_eq!(s.files[&name], other);
        assert_eq!(s.package.version, mine.package.version + 1);
        // a new picture under a new name: the old file no longer named, left out
        let renamed = edited(&mine, |v| {
            v["looks"][0]["views"][0]["picture"]["file"] = "front-2.webp".into()
        });
        let s = saved_with(&mine, &renamed, &brought(&[("front-2.webp", &other)], &[])).unwrap();
        assert_eq!(s.files["front-2.webp"], other);
        assert!(!s.files.contains_key(&name), "the file no longer named is left out");
        // a copy: a new name holding a file the package has, byte for byte (the copy's file is one the same save drops:
        // it is read before anything is dropped)
        let s = saved_with(&mine, &renamed, &brought(&[], &[("front-2.webp", &name)])).unwrap();
        assert_eq!(s.files["front-2.webp"], mine.files[&name]);
        assert!(!s.files.contains_key(&name));
        // nothing brought: the package's files the manifest names, as they were
        assert_eq!(saved(&mine, &text).unwrap().files, mine.files);
    }

    /// A new package's manifest as *New skin…* makes it: `id`, fitting `fits`, one look (`look`, JSON).
    fn new_manifest(id: &str, fits: &str, look: &Value) -> String {
        serde_json::json!({
            "schema": "ngfxe.skin/5",
            "id": id,
            "title": "My phone",
            "version": 1,
            "author": "Me",
            "fits": [fits],
            "looks": [look],
        })
        .to_string()
    }

    /// A photo of the person's own (a built-in picture with one pixel changed: its bytes no built-in package's) and
    /// its size.
    fn own_photo() -> (Vec<u8>, usize, usize) {
        let (_, bytes) = first_picture(&my_copy("x"));
        let p = ngfxe_skin::picture::decode_webp(&bytes).unwrap();
        (bytes, p.width, p.height)
    }

    /// A new package of the person's own is made from a manifest a page made: a photo look under the photo it brings,
    /// credited as the person's own with no licence (theirs to give before they share it), or a generic look with no
    /// file; written whole and opened as any of theirs. Refused in words, with nothing kept, where the rules refuse it.
    #[test]
    fn a_new_package_is_made_from_its_manifest_and_the_photo_it_brings() {
        let store = MemoryStorage::new();
        let board = photo_builtin();
        let fits = skin::builtin_one(board.id).unwrap().package.fits[0].clone();
        let (photo, w, h) = own_photo();
        let picture = serde_json::json!({
            "kind": "picture", "id": "photo", "title": "Photo",
            "views": [{ "side": "front", "picture": { "file": "front.webp", "credit": "My photo" }, "frame": [0, 0, w, h] }],
        });
        let text = new_manifest("my-phone", &fits, &picture);
        let made = now(stored::make_new(
            &store,
            &text,
            &brought(&[("front.webp", &photo)], &[]),
        ))
        .unwrap();
        assert_eq!(made, ("my-phone".to_owned(), 1));
        let f = now(stored::read(&store, "my-phone")).unwrap();
        assert_eq!(f.files["front.webp"], photo, "the photo's bytes as brought");
        assert!(f.check().is_ok(), "{}", f.check().why());
        // the editor opens it as any of the person's own
        let doc = opened("my-phone", &[listed(&f)]).unwrap();
        assert_eq!(doc.manifest, f.package.to_json());
        assert_eq!(doc.files, ["front.webp"]);
        assert!(doc.builtin.is_empty(), "its photo is no built-in picture");
        // colours alone: a generic look, no file
        let generic = serde_json::json!({ "kind": "generic", "id": "colours", "title": "Colours", "colours": {} });
        let text = new_manifest("my-colours", &fits, &generic);
        assert_eq!(
            now(stored::make_new(&store, &text, &Brought::default())).unwrap(),
            ("my-colours".to_owned(), 1)
        );
        // refused, nothing kept: one of the person's own, a built-in package's id, the photo not brought, a file
        // brought that the manifest does not name, a picture with no credit
        let refused = |text: &str, b: &Brought| now(stored::make_new(&store, text, b)).unwrap_err();
        let e = refused(&new_manifest("my-phone", &fits, &generic), &Brought::default());
        assert!(e.contains("one of your skins already"), "{e}");
        let e = refused(&new_manifest(board.id, &fits, &generic), &Brought::default());
        assert!(e.contains("is a built-in skin's id"), "{e}");
        let e = refused(&new_manifest("no-photo", &fits, &picture), &Brought::default());
        assert!(e.contains("`front.webp` is not in the package `no-photo`"), "{e}");
        let e = refused(
            &new_manifest("stray", &fits, &generic),
            &brought(&[("front.webp", &photo)], &[]),
        );
        assert!(e.contains("the manifest names no file `front.webp`"), "{e}");
        let mut uncredited = picture.clone();
        uncredited["views"][0]["picture"]["credit"] = "".into();
        let e = refused(
            &new_manifest("uncredited", &fits, &uncredited),
            &brought(&[("front.webp", &photo)], &[]),
        );
        assert!(
            e.contains("is not saved while it has errors") && e.contains("credit"),
            "{e}"
        );
        for gone in ["no-photo", "stray", "uncredited"] {
            assert!(now(stored::read(&store, gone)).is_err(), "{gone} was not written");
        }
    }

    /// A copy of a file the same save brings holds the brought bytes: a look's front given a new picture and its back
    /// the same picture under its own name (two views of one size: the 3220's Fun Shell, front and back).
    #[test]
    fn a_copy_of_a_brought_file_holds_its_bytes() {
        let mine = copy(
            &built_in("rh-37", shipped_files("rh-37")).unwrap(), // not-a-model-name: a built-in skin package's id
            "my-shell",
            "My shell",
        );
        let at = mine
            .package
            .looks
            .iter()
            .position(|l| l.views().len() == 2)
            .expect("a look of two views");
        let front = mine.package.looks[at].views()[0].picture.file.clone();
        let mut p = ngfxe_skin::picture::decode_webp(&mine.files[&front]).unwrap();
        p.rgb[0] ^= 0xff;
        let new = ngfxe_skin::picture::encode_webp(&p).unwrap();
        let text = edited(&mine, |v| {
            v["looks"][at]["views"][0]["picture"]["file"] = "shell-front-2.webp".into();
            v["looks"][at]["views"][1]["picture"]["file"] = "shell-back-2.webp".into();
        });
        let s = saved_with(
            &mine,
            &text,
            &brought(
                &[("shell-front-2.webp", &new)],
                &[("shell-back-2.webp", "shell-front-2.webp")],
            ),
        )
        .unwrap();
        assert_eq!(
            (&s.files["shell-front-2.webp"], &s.files["shell-back-2.webp"]),
            (&new, &new)
        );
    }

    /// A save's files refused, nothing kept: a picture the manifest names that neither the package nor the save holds,
    /// a file brought that it does not name, a name brought twice, a copy of a missing file, bytes that are not base64,
    /// and the check's findings on the resulting package. A copy onto a name the package has replaces that file, as a
    /// brought file does.
    #[test]
    fn a_saves_files_are_refused_in_words() {
        let mine = my_copy("my-copy");
        let (name, other) = first_picture(&mine);
        let text = edited(&mine, |_| {});
        let renamed = edited(&mine, |v| {
            v["looks"][0]["views"][0]["picture"]["file"] = "front-2.webp".into()
        });
        let refused = |text: &str, b: Brought| saved_with(&mine, text, &b).unwrap_err();
        let e = refused(&renamed, Brought::default());
        assert!(e.contains("`front-2.webp` is not in the package `my-copy`"), "{e}");
        let e = refused(&text, brought(&[("stray.webp", &other)], &[]));
        assert!(
            e.contains("`stray.webp` is brought, but the manifest names no file `stray.webp`"),
            "{e}"
        );
        let e = refused(
            &renamed,
            brought(&[("front-2.webp", &other)], &[("front-2.webp", &name)]),
        );
        assert!(e.contains("`front-2.webp` is brought twice"), "{e}");
        // a copy onto a name the package has: that file replaced by the copy's bytes (the same here)
        let s = saved_with(&mine, &text, &brought(&[], &[(&name, &name)])).unwrap();
        assert_eq!(s.files[&name], mine.files[&name]);
        let e = refused(&renamed, brought(&[], &[("front-2.webp", "nowhere.webp")]));
        assert!(
            e.contains("`front-2.webp` is a copy of `nowhere.webp`, which neither `my-copy` nor the save holds"),
            "{e}"
        );
        let e = Brought::of(
            &[SkinFileBytes {
                name: "front-2.webp".into(),
                bytes: "not base64!".into(),
            }],
            &[],
        )
        .unwrap_err();
        assert!(e.contains("`front-2.webp`: its bytes are not base64"), "{e}");
        // the check, on the package as it would be: a picture that is no picture
        let e = refused(&renamed, brought(&[("front-2.webp", b"not a picture")], &[]));
        assert!(e.starts_with("`my-copy` is not saved while it has errors: "), "{e}");
        // a copy's save takes them as an installed package's save does
        let b = photo_builtin();
        let source = built_in(b.id, shipped_files(b.id)).unwrap();
        let copy_text = edited(&source, |v| {
            v["id"] = "my-other".into();
            v["looks"][0]["views"][0]["picture"]["file"] = "front-2.webp".into();
        });
        let s = saved_copy_with(
            &source,
            &copy_text,
            &[],
            false,
            &brought(&[], &[("front-2.webp", &name)]),
        )
        .unwrap();
        assert_eq!(s.files["front-2.webp"], source.files[&name]);
        let e = saved_copy_with(&source, &copy_text, &[], false, &Brought::default()).unwrap_err();
        assert!(
            e.contains(&format!("`front-2.webp` is not in the package `{}`", b.id)),
            "{e}"
        );
    }

    /// The stored library writes a save with what it brings whole, and a refused one leaves the package as it was.
    #[test]
    fn a_stored_save_with_its_files_is_written_whole_or_not_at_all() {
        let store = MemoryStorage::new();
        now(stored::install(&store, &my_copy("my-copy"))).unwrap();
        let mine = now(stored::read(&store, "my-copy")).unwrap();
        let (name, other) = first_picture(&mine);
        let renamed = edited(&mine, |v| {
            v["looks"][0]["views"][0]["picture"]["file"] = "front-2.webp".into()
        });
        // refused: nothing written
        let e = now(stored::save(
            &store,
            "my-copy",
            &renamed,
            &brought(&[("front-2.webp", b"no")], &[]),
        ))
        .unwrap_err();
        assert!(e.contains("is not saved while it has errors"), "{e}");
        assert_eq!(now(stored::read(&store, "my-copy")).unwrap(), mine);
        // saved: the new picture in, the one no longer named out, a version up
        let v = now(stored::save(
            &store,
            "my-copy",
            &renamed,
            &brought(&[("front-2.webp", &other)], &[]),
        ))
        .unwrap();
        let back = now(stored::read(&store, "my-copy")).unwrap();
        assert_eq!(back.package.version, v);
        assert_eq!(back.files["front-2.webp"], other);
        assert!(!back.files.contains_key(&name));
        assert!(
            !now(store.exists(&format!("{SKINS}/my-copy/{name}"))),
            "the file no longer named is gone"
        );
    }

    /// A draft keeps its copies in its record and gives them back; a copy's name no draft's picture may have refused.
    #[test]
    fn a_draft_keeps_its_copies() {
        let copies = [SkinFileCopy {
            name: "back-2.webp".into(),
            from: "back.webp".into(),
        }];
        let record = keep_record(Some("my-copy"), Some(DOC), None, 1, &copies).unwrap();
        let d = kept_draft("my-copy", &record, vec!["front-2.webp".into()]).unwrap();
        assert_eq!(d.copies, copies);
        // a record before copies: none
        let plain = keep_record(Some("my-copy"), Some(DOC), None, 1, &[]).unwrap();
        assert!(kept_draft("my-copy", &plain, Vec::new()).unwrap().copies.is_empty());
        let bad = [SkinFileCopy {
            name: "../x".into(),
            from: "back.webp".into(),
        }];
        let e = keep_record(Some("my-copy"), Some(DOC), None, 1, &bad).unwrap_err();
        assert!(e.contains("`../x` cannot be a draft's picture"), "{e}");
    }

    #[test]
    fn a_saved_package_is_installed_in_its_place_and_its_draft_goes() {
        let store = MemoryStorage::new();
        now(stored::install(&store, &my_copy("my-copy"))).unwrap();
        now(store.write(&format!("{SKIN_DRAFTS}/my-copy/{SKIN_DRAFT_FILE}"), DRAFT.as_bytes())).unwrap();
        let mine = now(stored::read(&store, "my-copy")).unwrap();
        let v = now(stored::save(
            &store,
            "my-copy",
            &edited(&mine, |m| m["title"] = "Silver".into()),
            &Brought::default(),
        ))
        .unwrap();
        assert_eq!(v, mine.package.version + 1);
        let back = now(stored::read(&store, "my-copy")).unwrap();
        assert_eq!((back.package.title.as_str(), back.package.version), ("Silver", v));
        assert!(now(stored::drafts(&store)).is_empty(), "its draft went with the save");
        // a built-in package's id, said before any read; no installed package of that id, said
        let b = photo_builtin();
        let e = now(stored::save(&store, b.id, b.manifest, &Brought::default())).unwrap_err();
        assert!(e.contains("is a built-in skin: it is saved as a copy"), "{e}");
        let e = now(stored::save(
            &store,
            "not-mine",
            &mine.package.to_json(),
            &Brought::default(),
        ))
        .unwrap_err();
        assert!(e.contains("not-mine"), "{e}");
    }

    #[test]
    fn a_copy_is_saved_under_its_own_id_its_pictures_bytes_and_terms_as_they_were_and_refuses_in_words() {
        let store = MemoryStorage::new();
        let b = photo_builtin();
        let builtin = built_in(b.id, shipped_files(b.id)).unwrap();
        // the built-in package edited, saved as a copy of the person's own
        let text = edited(&builtin, |v| {
            v["id"] = "my-front".into();
            v["title"] = "My front".into();
            v["author"] = "me".into();
        });
        let (id, version) = now(stored::save_copy(
            &store,
            b.id,
            shipped_files(b.id),
            &text,
            (false, &Brought::default()),
        ))
        .unwrap();
        assert_eq!((id.as_str(), version), ("my-front", builtin.package.version));
        let copy = now(stored::read(&store, "my-front")).unwrap();
        // its pictures the built-in package's bytes, their rights as the publisher gave them
        for (name, bytes) in &builtin.files {
            assert_eq!(copy.files.get(name), Some(bytes), "{name}");
        }
        let rights = |f: &Folder| -> Vec<Rights> { f.package.pictures().map(|(_, _, p)| p.rights.clone()).collect() };
        assert_eq!(rights(&copy), rights(&builtin));
        // a picture changed on the way: refused, named
        let mut changed = shipped_files(b.id);
        let first = builtin.package.looks[0].views()[0].picture.file.clone();
        let n = changed.iter().position(|(f, _)| *f == first).unwrap();
        changed[n].1[0] ^= 0xff;
        let e = now(stored::save_copy(
            &store,
            b.id,
            changed,
            &text,
            (true, &Brought::default()),
        ))
        .unwrap_err();
        assert!(e.contains(&first), "{e}");
        // the publisher's terms edited away: refused, the picture named
        let away = edited(&builtin, |v| {
            v["id"] = "my-front-2".into();
            v["looks"][0]["views"][0]["picture"]["credit"] = "me".into();
        });
        let e = now(stored::save_copy(
            &store,
            b.id,
            shipped_files(b.id),
            &away,
            (false, &Brought::default()),
        ))
        .unwrap_err();
        assert!(e.contains(&format!("`{first}` is a built-in package's picture")), "{e}");
        // one of mine already: asked to replace; replaced when told
        let e = now(stored::save_copy(
            &store,
            b.id,
            shipped_files(b.id),
            &text,
            (false, &Brought::default()),
        ))
        .unwrap_err();
        assert!(e.contains("`my-front` is one of your skins already"), "{e}");
        now(stored::save_copy(
            &store,
            b.id,
            shipped_files(b.id),
            &text,
            (true, &Brought::default()),
        ))
        .unwrap();
        // a built-in package's id, and the id it is copied from: refused
        let builtin_id = edited(&builtin, |v| v["id"] = b.id.into());
        let e = now(stored::save_copy(
            &store,
            "my-front",
            Vec::new(),
            &builtin_id,
            (false, &Brought::default()),
        ))
        .unwrap_err();
        assert!(e.contains("is a built-in skin's id"), "{e}");
        let own_id = edited(&copy, |v| v["title"] = "Again".into());
        let e = now(stored::save_copy(
            &store,
            "my-front",
            Vec::new(),
            &own_id,
            (false, &Brought::default()),
        ))
        .unwrap_err();
        assert!(e.contains("a copy needs an id of its own"), "{e}");
    }

    #[test]
    fn a_rename_changes_only_the_title_and_the_export_carries_it() {
        let store = MemoryStorage::new();
        let f = my_copy("my-copy");
        now(stored::install(&store, &f)).unwrap();
        let read = now(stored::read(&store, "my-copy")).unwrap();
        let r = renamed(&read, "Silver");
        now(stored::install(&store, &r)).unwrap();
        let (out, _) = Folder::from_zip(&export(&now(stored::read(&store, "my-copy")).unwrap()).unwrap()).unwrap();
        assert_eq!(out.package.title, "Silver");
        assert_eq!(out.package.id, "my-copy");
        assert_eq!(out.files, f.files, "the files as they were");
        let mut p = out.package.clone();
        p.title.clone_from(&f.package.title);
        assert_eq!(p.to_json(), f.package.to_json(), "nothing else changed");
    }

    #[test]
    fn the_library_lists_the_built_in_packages_then_mine_and_those_it_cannot_use_and_says_one_a_built_in_hides() {
        let mine = listed(&my_copy("my-copy"));
        let mut hidden = mine.clone();
        skin::BUILTIN[0].id.clone_into(&mut hidden.package.id);
        let draft = draft_of("my-copy", DRAFT).unwrap();
        let installed = Installed {
            packages: vec![hidden, mine],
            unusable: vec![skin::Unusable {
                id: "old-one".to_owned(),
                why: "made for an older ngfxe (`ngfxe.skin/4`). This version reads `ngfxe.skin/5` only.".to_owned(),
            }],
        };
        let l = library(&installed, &[draft], 42);
        let ids: Vec<(&str, bool)> = l.packages.iter().map(|p| (p.id.as_str(), p.built_in)).collect();
        let built: Vec<(&str, bool)> = skin::BUILTIN.iter().map(|b| (b.id, true)).collect();
        assert_eq!(
            ids[..built.len()],
            built[..],
            "the built-in packages first, in their ids' order"
        );
        assert_eq!(
            ids[built.len()..],
            [("my-copy", false), ("old-one", false)],
            "then mine, the hidden one left out, then the one this ngfxe cannot use"
        );
        assert_eq!(l.notices.len(), 1, "{:?}", l.notices);
        assert!(l.notices[0].contains(skin::BUILTIN[0].id));
        let p = &l.packages[built.len()];
        assert_eq!(p.title, "My copy");
        assert!(p.findings.is_empty(), "the checks pass: {:?}", p.findings);
        assert!(p.front.is_some(), "a picture for its card");
        assert!(!p.skins.is_empty() && !p.fits.is_empty());
        assert_eq!(p.skins[0].front, p.front, "its first look's picture the card's");
        // each built-in package's picture looks name their own front, a file it ships (the card's look switcher)
        for b in &l.packages[..built.len()] {
            for look in b.skins.iter().filter(|s| s.kind == SkinKind::Picture) {
                let f = look
                    .front
                    .as_deref()
                    .unwrap_or_else(|| panic!("{}/{} names no front picture", b.id, look.id));
                let [_, _, w, h] = look
                    .frame
                    .unwrap_or_else(|| panic!("{}/{} names no frame", b.id, look.id));
                assert!(w > 0 && h > 0, "{}/{}: an empty frame", b.id, look.id);
                assert!(
                    b.files.iter().any(|x| x == f),
                    "{}/{}: {f} is not shipped",
                    b.id,
                    look.id
                );
            }
        }
        let old = l.packages.last().unwrap();
        assert!(
            old.findings.len() == 1 && old.findings[0].contains("made for an older ngfxe"),
            "{:?}",
            old.findings
        );
        assert!(old.skins.is_empty() && old.files.is_empty());
        assert_eq!((l.drafts.len(), l.used), (1, 42));
    }

    /// A picture look's card has a monochrome phone's empty glass: the screen's place in the picture, in the display's
    /// unlit colour. A colour phone's card has none, nor has a package that names no phone.
    #[test]
    fn a_looks_card_has_a_monochrome_phones_empty_glass() {
        let mut l = listed(&my_copy("my-copy"));
        let screen = front_of(&l.package.looks[0]).unwrap().screens[0].rect;
        let mut seen = [0, 0];
        for product in ngfxe_catalogue::CATALOGUE.products() {
            let Some(board) = product.boards.first() else { continue };
            let face = crate::face::catalogue_face(board.id).unwrap();
            l.package.fits = vec![product.designator.to_owned()];
            let card = package_of(&l, false).skins[0].glass;
            let unlit = face.glass.map(|glass| SkinGlass {
                screen,
                ground: glass.unlit.ground,
            });
            assert_eq!(card, unlit, "{}", product.designator);
            seen[usize::from(card.is_some())] += 1;
        }
        assert!(seen.iter().all(|&n| n > 0), "both kinds are registered: {seen:?}");
        l.package.fits.clear();
        assert_eq!(package_of(&l, false).skins[0].glass, None);
    }

    #[test]
    fn a_duplicate_asks_to_replace_one_of_mine_and_refuses_a_reserved_id() {
        let source = my_copy("my-copy");
        let r = duplicate(&source, "my-copy", "Again", &["my-copy"], false).unwrap_err();
        assert!(r.mine && r.words.contains("my-copy"), "{r:?}");
        let again = duplicate(&source, "my-copy", "Again", &["my-copy"], true).unwrap();
        assert_eq!(again.package.title, "Again");
        let r = duplicate(&source, skin::BUILTIN[0].id, "No", &[], true).unwrap_err();
        assert!(!r.mine && r.words.contains("built-in"), "{r:?}");
    }

    #[test]
    fn the_desktops_embedded_copy_with_a_wrong_byte_refuses_the_duplicate_naming_the_picture() {
        let b = photo_builtin();
        let given = shipped_files(b.id);
        let file = |path: &str| -> Option<Vec<u8>> {
            let name = path.strip_prefix(&format!("/skins/{}/", b.id))?;
            given.iter().find(|(n, _)| n == name).map(|(_, bytes)| bytes.clone())
        };
        assert!(built_in_by(b.id, file).is_ok(), "the embedded copy as it ships");
        let picture = b.pictures[0].file;
        let wrong = |path: &str| -> Option<Vec<u8>> {
            let mut bytes = file(path)?;
            if path.ends_with(picture) {
                bytes[0] ^= 1;
            }
            Some(bytes)
        };
        let why = built_in_by(b.id, wrong).unwrap_err();
        assert!(why.contains(picture), "{why}");
        let none = |_: &str| -> Option<Vec<u8>> { None };
        assert!(built_in_by(b.id, none).unwrap_err().contains("missing"));
    }

    /// A memory storage whose `fail_at`th write fails (counted from 1), as a storage that runs out of room part-way.
    pub(crate) struct Failing {
        pub(crate) inner: MemoryStorage,
        pub(crate) writes: core::cell::Cell<u32>,
        pub(crate) fail_at: u32,
    }

    impl Storage for Failing {
        fn kind(&self) -> &'static str {
            "memory that fails a write"
        }
        async fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
            self.inner.read(path).await
        }
        async fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            let n = self.writes.get() + 1;
            self.writes.set(n);
            if n == self.fail_at {
                return Err(format!("{path}: no room left (a test)"));
            }
            self.inner.write(path, bytes).await
        }
        async fn append(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            self.inner.append(path, bytes).await
        }
        async fn list(&self, dir: &str) -> Result<Vec<(String, bool)>, String> {
            self.inner.list(dir).await
        }
        async fn remove(&self, path: &str) -> Result<(), String> {
            self.inner.remove(path).await
        }
        async fn exists(&self, path: &str) -> bool {
            self.inner.exists(path).await
        }
    }

    /// The built-in package with the most files a page loads of it, copied as the person's own package `id`.
    fn my_largest_copy(id: &str) -> Folder {
        let b = skin::BUILTIN
            .iter()
            .max_by_key(|b| skin::builtin_one(b.id).map_or(0, |l| l.package.shipped().len()))
            .expect("a built-in package");
        copy(&built_in(b.id, shipped_files(b.id)).unwrap(), id, "My copy")
    }

    #[test]
    fn an_install_that_fails_at_its_third_write_leaves_the_previous_package_whole() {
        let store = Failing {
            inner: MemoryStorage::new(),
            writes: core::cell::Cell::new(0),
            fail_at: u32::MAX,
        };
        let before = my_largest_copy("my-copy");
        assert!(before.contents().len() >= 3, "a package of three files or more");
        now(stored::install(&store, &before)).unwrap();
        let was = now(stored::read(&store, "my-copy")).unwrap();
        // the same package again, its title changed, the storage failing at the install's third write
        let after = renamed(&was, "Silver");
        store.writes.set(0);
        let store = Failing { fail_at: 3, ..store };
        let e = now(stored::install(&store, &after)).unwrap_err();
        assert!(e.contains("no room left"), "{e}");
        // the package installed before, whole: its manifest and every file as they were
        let back = now(stored::read(&store, "my-copy")).unwrap();
        assert_eq!(back.text, was.text);
        assert_eq!(back.files, was.files);
        assert_eq!(now(stored::load(&store)).packages.len(), 1, "listed as before");
        // and the next install, with room, replaces it
        let store = Failing {
            fail_at: u32::MAX,
            ..store
        };
        now(stored::install(&store, &after)).unwrap();
        assert_eq!(now(stored::read(&store, "my-copy")).unwrap().package.title, "Silver");
        assert!(
            store
                .inner
                .paths()
                .iter()
                .all(|p| p.starts_with(&format!("{SKINS}/my-copy/"))),
            "nothing left beside it: {:?}",
            store.inner.paths()
        );
    }

    #[test]
    fn save_in_place_keeps_a_built_in_pictures_terms() {
        // a duplicate of a built-in package: its pictures the built-in package's, by their bytes
        let store = MemoryStorage::new();
        now(stored::install(&store, &my_copy("my-copy"))).unwrap();
        let mine = now(stored::read(&store, "my-copy")).unwrap();
        let first = mine.package.looks[0].views()[0].picture.file.clone();
        // its publisher's credit edited away: refused, the picture named, as a copy is
        let away = edited(&mine, |v| v["looks"][0]["views"][0]["picture"]["credit"] = "me".into());
        let e = saved(&mine, &away).unwrap_err();
        assert!(e.contains(&format!("`{first}` is a built-in package's picture")), "{e}");
        let e = now(stored::save(&store, "my-copy", &away, &Brought::default())).unwrap_err();
        assert!(e.contains(&format!("`{first}` is a built-in package's picture")), "{e}");
        // anything else edited: saved
        let title = edited(&mine, |v| v["title"] = "Silver".into());
        assert!(saved(&mine, &title).is_ok());
    }

    /// A memory storage that counts the files it reads.
    struct Counting {
        inner: MemoryStorage,
        reads: core::cell::Cell<u32>,
    }

    impl Storage for Counting {
        fn kind(&self) -> &'static str {
            "memory that counts its reads"
        }
        async fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
            self.reads.set(self.reads.get() + 1);
            self.inner.read(path).await
        }
        async fn write(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            self.inner.write(path, bytes).await
        }
        async fn append(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            self.inner.append(path, bytes).await
        }
        async fn list(&self, dir: &str) -> Result<Vec<(String, bool)>, String> {
            self.inner.list(dir).await
        }
        async fn remove(&self, path: &str) -> Result<(), String> {
            self.inner.remove(path).await
        }
        async fn exists(&self, path: &str) -> bool {
            self.inner.exists(path).await
        }
        async fn rename(&self, from: &str, to: &str) -> Result<(), String> {
            self.inner.rename(from, to).await
        }
        async fn size(&self, path: &str) -> Result<Option<u64>, String> {
            self.inner.size(path).await
        }
    }

    #[test]
    fn the_library_sizes_need_no_file_read() {
        let store = Counting {
            inner: MemoryStorage::new(),
            reads: core::cell::Cell::new(0),
        };
        now(stored::install(&store.inner, &my_copy("my-copy"))).unwrap();
        store.inner.put(
            &format!("{SKIN_DRAFTS}/my-copy/{SKIN_DRAFT_FILE}"),
            DRAFT.as_bytes().to_vec(),
        );
        let all: u64 = store
            .inner
            .paths()
            .iter()
            .map(|p| store.inner.get(p).map_or(0, |b| b.len() as u64))
            .sum();
        assert_eq!(now(stored::used(&store)), all);
        assert_eq!(store.reads.get(), 0, "no file read");
    }

    /// A draft's document as the editor keeps it, and its block (the editor's own, which the core keeps as given).
    const DOC: &str = r#"{"title": "My copy", "fits": ["AB-12"], "looks": []}"#;
    const BLOCK: &str = r#"{"format": 5, "view": "front", "mirror": {"on": true, "axes": {}, "locked": true}}"#;

    #[test]
    fn a_kept_draft_is_read_back_with_its_editor_block_and_pictures() {
        let store = MemoryStorage::new();
        let json = |t: &str| serde_json::from_str::<Value>(t).unwrap();
        let record = draft_record("my-copy", 1_763_200_000_000, DOC, Some(BLOCK)).unwrap();
        let pictures = vec![("front.png".to_owned(), vec![1u8, 2, 3])];
        now(stored::keep_draft(&store, "my-copy", &record, &pictures)).unwrap();
        let d = now(stored::read_draft(&store, "my-copy")).unwrap();
        assert_eq!(
            (d.id.as_str(), d.package.as_str(), d.changed),
            ("my-copy", "my-copy", 1_763_200_000_000)
        );
        assert_eq!(json(&d.manifest), json(DOC), "the document as it was kept");
        assert_eq!(
            d.editor.as_deref().map(json),
            Some(json(BLOCK)),
            "the block as it was given"
        );
        assert_eq!(d.files, ["front.png"]);
        assert_eq!(
            now(stored::draft_picture(&store, "my-copy", "front.png")).unwrap(),
            [1, 2, 3]
        );
        // listed as the library lists a draft: its title and the phones it fits the document's
        assert_eq!(
            now(stored::drafts(&store)),
            [SkinDraft {
                id: "my-copy".to_owned(),
                package: "my-copy".to_owned(),
                title: "My copy".to_owned(),
                fits: vec!["AB-12".to_owned()],
                changed: 1_763_200_000_000,
            }]
        );
        // kept again, with no picture and no block: the draft is the new one whole, its old picture gone
        let again = draft_record("my-copy", 1_763_200_001_000, DOC, None).unwrap();
        now(stored::keep_draft(&store, "my-copy", &again, &[])).unwrap();
        let d = now(stored::read_draft(&store, "my-copy")).unwrap();
        assert_eq!((d.changed, d.editor, d.files.len()), (1_763_200_001_000, None, 0));
        // a keep that fails at its second write leaves the draft as it was, nothing beside it
        let failing = Failing {
            inner: store.clone(),
            writes: core::cell::Cell::new(0),
            fail_at: 2,
        };
        assert!(now(stored::keep_draft(&failing, "my-copy", &record, &pictures)).is_err());
        assert_eq!(
            now(stored::read_draft(&store, "my-copy")).unwrap().changed,
            1_763_200_001_000
        );
        assert_eq!(store.paths(), [format!("{SKIN_DRAFTS}/my-copy/{SKIN_DRAFT_FILE}")]);
        // refused: a document or a block that is no JSON, a package's id no package has
        assert!(
            draft_record("my-copy", 1, "not json", None)
                .unwrap_err()
                .contains("is not JSON")
        );
        assert!(
            draft_record("my-copy", 1, "[1]", None)
                .unwrap_err()
                .contains("a JSON object")
        );
        assert!(
            draft_record("my-copy", 1, DOC, Some("{"))
                .unwrap_err()
                .contains("editor block is not JSON")
        );
        assert!(
            draft_record("Not An Id", 1, DOC, None)
                .unwrap_err()
                .contains("no skin's id")
        );
        // a picture's name no draft's picture has; an id no draft has; a built-in package's
        for bad in ["../front.png", SKIN_DRAFT_FILE, ".hidden", "a/b.png", ""] {
            let e = now(stored::keep_draft(
                &store,
                "my-copy",
                &record,
                &[(bad.to_owned(), vec![1])],
            ))
            .unwrap_err();
            assert!(e.contains("cannot be a draft's picture"), "{bad}: {e}");
        }
        assert!(now(stored::keep_draft(&store, "../skins", &record, &[])).is_err());
        let b = skin::BUILTIN[0].id;
        let e = now(stored::keep_draft(&store, b, &record, &[])).unwrap_err();
        assert!(e.contains("it is edited as a copy"), "{e}");
        assert!(
            now(stored::read_draft(&store, "none"))
                .unwrap_err()
                .contains("no skin draft none")
        );
        assert!(now(stored::draft_picture(&store, "my-copy", SKIN_DRAFT_FILE)).is_err());
        store.put(&format!("{SKIN_DRAFTS}/broken/{SKIN_DRAFT_FILE}"), b"{}".to_vec());
        let e = now(stored::read_draft(&store, "broken")).unwrap_err();
        assert!(e.starts_with("the draft broken does not read"), "{e}");
    }

    #[test]
    fn a_draft_of_a_copy_not_yet_saved_is_kept_under_its_own_id() {
        let store = MemoryStorage::new();
        let b = photo_builtin();
        // the built-in package edited: kept as its copy's draft, under the id the copy is offered, of the package it
        // copies
        let id = offered_id(b.id, &[]);
        let mut doc: Value = serde_json::from_str(b.manifest).unwrap();
        doc["id"] = id.clone().into();
        doc["title"] = "My front".into();
        let record = draft_record(b.id, 1_763_200_000_000, &doc.to_string(), None).unwrap();
        now(stored::keep_draft(&store, &id, &record, &[])).unwrap();
        let listed: Vec<(String, String, String)> = now(stored::drafts(&store))
            .into_iter()
            .map(|d| (d.id, d.package, d.title))
            .collect();
        assert_eq!(listed, [(id.clone(), b.id.to_owned(), "My front".to_owned())]);
        assert_eq!(now(stored::read_draft(&store, &id)).unwrap().package, b.id);
        // saved as that copy: its draft goes with the save
        now(stored::save_copy(
            &store,
            b.id,
            shipped_files(b.id),
            &doc.to_string(),
            (false, &Brought::default()),
        ))
        .unwrap();
        assert!(now(stored::drafts(&store)).is_empty(), "its draft went with the save");
        assert_eq!(now(stored::read(&store, &id)).unwrap().package.title, "My front");
    }

    #[test]
    fn a_copy_of_a_built_in_package_opens_with_the_pictures_its_page_loads() {
        // opened: each view's picture once, each one a frontend may ask a host for (`Command::SkinFile`)
        let dup = listed(&my_copy("my-copy"));
        let o = opened("my-copy", std::slice::from_ref(&dup)).unwrap();
        let mut pictures: Vec<String> = Vec::new();
        for (_, _, p) in dup.package.pictures() {
            if !pictures.contains(&p.file) {
                pictures.push(p.file.clone());
            }
        }
        assert_eq!(o.files, pictures);
        assert!(!pictures.is_empty());
    }

    #[test]
    fn skin_open_marks_built_in_pictures_by_their_bytes() {
        let b = photo_builtin();
        let photos: Vec<String> = b.pictures.iter().map(|p| p.file.to_owned()).collect();
        assert!(!photos.is_empty());
        // a built-in package's own pictures, and a duplicate's: the built-in package's, by their bytes
        assert_eq!(opened(b.id, &[]).unwrap().builtin, photos);
        let dup = my_copy("my-copy");
        assert_eq!(
            opened("my-copy", std::slice::from_ref(&listed(&dup))).unwrap().builtin,
            photos
        );
        // a picture of its own: not marked
        let own = own_picture(&dup);
        let o = opened("my-copy", std::slice::from_ref(&listed(&own))).unwrap();
        let file = &own.package.looks[0].views()[0].picture.file;
        assert!(!o.builtin.contains(file), "{:?}", o.builtin);
    }

    /// What `ngfxe skin check` reports of a package (`ngfxe-cli`'s `skin` report): whether it finds an error (of the
    /// package's own check, of the phones it fits, or of a look's fit to a registered board the package names) and
    /// whether a look fits a board. Valid means no error and a board fitted.
    struct SkinCheckSays {
        errors: bool,
        fits: bool,
    }

    /// [`SkinCheckSays`] of `f`. Its check of the pictures against their cutouts only adds a note for a package whose
    /// originals are held outside it, as a built-in duplicate's are, and is left out here.
    fn skin_check_says(f: &Folder) -> SkinCheckSays {
        let p = &f.package;
        let all = crate::skincheck::registered();
        let mut says = SkinCheckSays {
            errors: !f.check().is_ok() || !p.check_faces(|d| crate::skincheck::face_of(&all, d)).is_ok(),
            fits: false,
        };
        for d in all.iter().filter(|d| p.names(d)) {
            for fit in p.fit(d) {
                says.fits |= fit.offered;
                says.errors |= !fit.report.errors.is_empty();
            }
        }
        says
    }

    /// The first view's entry of the key `5` in a manifest's JSON: its own JSON.
    fn five(v: &mut Value) -> &mut Value {
        v["looks"][0]["views"][0]["keys"]
            .as_array_mut()
            .and_then(|o| o.iter_mut().find(|o| o["key"] == "5"))
            .expect("the first view places the key 5")
    }

    /// Moves a ring's point `index` `dx` pixels right, as the editor's points tool does: a corner's or rounded corner's
    /// position, a curve point's `at` (its handles, offsets from it, move with it).
    fn moved(ring: &mut Value, index: usize, dx: f64) {
        let p = &mut ring[index];
        let x = if p.is_array() { &mut p[0] } else { &mut p["at"][0] };
        *x = (x.as_f64().unwrap() + dx).into();
    }

    #[test]
    fn a_scripted_edit_saved_as_a_copy_gets_ngfxe_skin_checks_verdict() {
        // each built-in package's first view's key 5 edited as the editor edits it: its point 1 three pixels right with
        // the keyboard, dragged past the frame's right edge, and the key renamed to one the phone lacks in its
        // properties
        type Edit = fn(&mut Value);
        let edits: [(&str, Edit, Option<bool>); 3] = [
            (
                "point 1 three pixels right",
                |v| moved(&mut five(v)["outline"], 1, 3.0),
                None,
            ),
            (
                "point 1 past the frame's right edge",
                |v| {
                    let frame = &v["looks"][0]["views"][0]["frame"];
                    let right = frame[0].as_f64().unwrap() + frame[2].as_f64().unwrap();
                    let k = five(v);
                    let p = &k["outline"][1];
                    let x = if p.is_array() {
                        p[0].as_f64()
                    } else {
                        p["at"][0].as_f64()
                    }
                    .unwrap();
                    moved(&mut k["outline"], 1, right + 10.0 - x);
                },
                Some(false),
            ),
            (
                "named a key the phone lacks",
                |v| five(v)["key"] = "x".into(),
                Some(false),
            ),
        ];
        let (mut saved_any, mut fitted) = (false, 0);
        for b in skin::BUILTIN.iter() {
            let builtin = built_in(b.id, shipped_files(b.id)).unwrap();
            if !builtin
                .package
                .looks
                .first()
                .is_some_and(|l| l.views().first().is_some_and(|v| v.key("5").is_some()))
            {
                continue;
            }
            // a package whose phone this build does not register (the 6230's, whose family is in no default bundle)
            // fits no board here: `ngfxe skin check` reports it not valid for that alone, as shipped, and the editor,
            // with no board to fit it to, saves it; its verdict is held to the rest of the check's, no error
            let registered = skin_check_says(&builtin).fits;
            fitted += usize::from(registered);
            for (what, edit, want) in &edits {
                let store = MemoryStorage::new();
                let id = offered_id(b.id, &[]);
                let text = edited(&builtin, |v| {
                    v["id"] = id.as_str().into();
                    v["title"] = format!("{} copy", builtin.package.title).into();
                    edit(v);
                });
                // the editor's save: *Save a copy…* enabled while the core's check of the document finds no error
                // (`copyWhy`), then the core's save of the copy
                let clean = crate::skincheck::checked(&text, None, None)
                    .unwrap()
                    .findings
                    .iter()
                    .all(|f| !f.error);
                let saved = clean
                    && now(stored::save_copy(
                        &store,
                        b.id,
                        shipped_files(b.id),
                        &text,
                        (false, &Brought::default()),
                    ))
                    .is_ok();
                // what `ngfxe skin check` says of the copy as the host keeps it, else of the package it would have been
                let f = if saved {
                    now(stored::read(&store, &id)).unwrap()
                } else {
                    Folder::from_parts(&text, builtin.files.clone()).unwrap()
                };
                let says = skin_check_says(&f);
                let valid = !says.errors && (says.fits || !registered);
                assert_eq!(saved, valid, "{}: key 5's {what}", b.id);
                // what each edit must come to where the package's phone is registered (a key the phone lacks is
                // reported by its board alone)
                if let Some(w) = want.filter(|_| registered) {
                    assert_eq!(saved, w, "{}: key 5's {what}", b.id);
                }
                saved_any |= saved;
            }
        }
        assert!(saved_any, "an edit saved: the verdicts are not all refusals");
        assert!(
            fitted > 0,
            "a built-in package fits a registered board: the whole verdict held"
        );
    }

    #[test]
    fn a_running_phone_is_offered_a_package_the_library_installed() {
        // a family that is off has its packages here and its boards nowhere: the first package that a board takes
        let boards = ngfxe_catalogue::CATALOGUE.boards();
        let faces: Vec<_> = boards.filter_map(|b| Some((b.id, running_skins(b.id, &[])?))).collect();
        let taken = |pkg: &str| faces.iter().find(|(_, s)| s.iter().any(|s| s.package == pkg));
        let (pkg, (board, before)) = skin::BUILTIN
            .iter()
            .filter(|b| !b.pictures.is_empty())
            .find_map(|b| Some((b.id, taken(b.id)?)))
            .expect("a built-in package with pictures that a registered board takes");
        let after = running_skins(board, &[listed(&copy_of(pkg, "my-copy"))]).unwrap();
        assert!(!before.iter().any(|s| s.package == "my-copy"));
        assert!(
            after.iter().any(|s| s.package == "my-copy" && s.installed),
            "the copy offered"
        );
    }
}
