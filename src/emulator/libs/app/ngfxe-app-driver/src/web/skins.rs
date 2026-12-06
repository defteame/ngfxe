// SPDX-License-Identifier: MPL-2.0

//! The web's imported skins (`docs/architecture/apps.md#phone-skins`), kept in the browser's storage by the shell
//! (`ngfxe_app_shell::web::skins`: a folder each in `skins/<id>/`, listed, imported and deleted there). This is the web
//! core's side: a dropped or picked folder's files or `.ngfxe-skin` files read into packages
//! ([`ImportFor::Skins`](ngfxe_app_proto::protocol::ImportFor)) and imported one by one, each in the report; the
//! packages listed into the core at `hello` (a package a built-in one hides reported in a notice:
//! `ngfxe_app_shell::skin::hidden`) and after every import or deletion; their pictures sent to the page on request
//! ([`picture`]), a draft's new ones too; the editor's drafts kept ([`keep`], its new pictures the page's files beside
//! the command) and read back ([`read_draft`]). The built-in skins' manifests are compiled in
//! (`ngfxe_app_shell::skin::BUILTIN`), their pictures beside the page.

use std::collections::BTreeMap;
use std::rc::Rc;

use ngfxe_app_model::command::Notice;
use ngfxe_app_model::store::layout::SKINS;
use ngfxe_app_proto::protocol::{Event, ImportReport, LeftOut, SkinFileBytes, SkinFileCopy};
use ngfxe_app_shell::skin;
use ngfxe_app_shell::skinedit::{self, Refusal};
use ngfxe_skin::v5::{EXTENSION, Folder, MAX_SHIPPED_BYTES};
use wasm_bindgen::JsValue;

use super::library::NO_STORE;
use super::{Shared, answer, failed, files, post, post_blob};
use ngfxe_app_shell::web::skins as stored;
use ngfxe_app_shell::web::store::Store;

/// Lists the installed packages again into the core.
pub async fn reload(w: &Shared, store: &Store) {
    let skins = stored::load(store).await;
    w.borrow_mut().skins = Rc::new(skins);
}

/// Imports the packages among dropped or picked files (their handles, in the order of `paths`, each path relative to
/// what was dropped): each `.ngfxe-skin` alone, the other files grouped by the folder they came in. Returns the report;
/// the library follows.
pub async fn install(w: &Shared, paths: &[String], handles: &[JsValue]) -> ImportReport {
    let Some(store) = w.borrow().store.clone() else {
        return ImportReport::notes(vec!["no storage: nothing installed".to_owned()]);
    };
    let mut report = ImportReport::default();
    let mut folders: BTreeMap<String, Vec<(String, Vec<u8>)>> = BTreeMap::new();
    let mut total = 0usize;
    for (i, h) in handles.iter().enumerate() {
        let given = paths.get(i).cloned().unwrap_or_default();
        let path = if given.is_empty() {
            files::name_of(h, "")
        } else {
            given.replace('\\', "/")
        };
        let bytes = match files::read(h).await {
            Ok(b) => b,
            Err(e) => {
                report.left_out.push(LeftOut::new(path, format!("not read: {e}")));
                continue;
            }
        };
        total = total.saturating_add(bytes.len());
        if total > 4 * MAX_SHIPPED_BYTES {
            report
                .notes
                .push("more files than skins hold: the rest left".to_owned());
            break;
        }
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(&format!(".{EXTENSION}")) || lower.ends_with(".zip") {
            let r = match Folder::from_zip(&bytes) {
                Ok((pkg, _)) => stored::install(&store, &pkg).await,
                Err(e) => Err(e),
            };
            match r {
                Ok(l) => report.notes.push(format!("{path}: {l}")),
                Err(e) => report.left_out.push(LeftOut::new(path, e)),
            }
        } else {
            let top = path.split_once('/').map_or("", |(t, _)| t).to_owned();
            folders.entry(top).or_default().push((path, bytes));
        }
    }
    for (folder, group) in folders {
        let shown = if folder.is_empty() {
            "the files".to_owned()
        } else {
            format!("{folder}/")
        };
        let r = match Folder::from_files(group) {
            Ok((pkg, _)) => stored::install(&store, &pkg).await,
            Err(e) => Err(e),
        };
        match r {
            Ok(l) => report.notes.push(format!("{shown}: {l}")),
            Err(e) => report.left_out.push(LeftOut::new(shown, e)),
        }
    }
    reload(w, &store).await;
    report
}

/// Removes the installed package `id`.
pub async fn remove(w: &Shared, id: &str) -> Result<(), String> {
    let Some(store) = w.borrow().store.clone() else {
        return Err("no storage".to_owned());
    };
    stored::remove(&store, id).await?;
    reload(w, &store).await;
    Ok(())
}

/// The type a picture is sent to the page as, by its file name: `image/svg+xml` for an SVG drawing (the page draws it
/// as an image), a raster picture's by its format.
fn mime(file: &str) -> &'static str {
    if ngfxe_skin::v5::is_svg_name(file) {
        return "image/svg+xml";
    }
    match ngfxe_skin::v5::format_of(file) {
        Some(ngfxe_skin::Format::Png) => "image/png",
        Some(ngfxe_skin::Format::Webp) => "image/webp",
        Some(ngfxe_skin::Format::Jpeg) => "image/jpeg",
        _ => "application/octet-stream",
    }
}

/// An imported skin's picture (a view's: a file a frontend loads), held to the picture the package was listed with, to
/// the page ([`Event::SkinFile`], its bytes beside); with `draft`, a draft's new picture as kept.
pub async fn picture(w: &Shared, id: String, file: String, draft: bool) {
    let answer = |error: Option<String>| Event::SkinFile {
        id: id.clone(),
        file: file.clone(),
        error,
    };
    let installed = Rc::clone(&w.borrow().skins);
    let Some(store) = w.borrow().store.clone() else {
        post(w, answer(Some("no storage".to_owned())));
        return;
    };
    if draft {
        match stored::draft_picture(&store, &id, &file).await {
            Ok(bytes) => {
                post_blob(w, &answer(None), &bytes, mime(&file));
            }
            Err(why) => post(w, answer(Some(why))),
        }
        return;
    }
    let p = match skin::served_picture(&installed.packages, &id, &file) {
        Ok(p) => p,
        Err(why) => {
            post(w, answer(Some(why)));
            return;
        }
    };
    let bytes = match store.read(&format!("{SKINS}/{id}/{file}")).await {
        Ok(Some(b)) => b,
        Ok(None) => {
            post(w, answer(Some(format!("{file} is not in the skin {id}"))));
            return;
        }
        Err(e) => {
            post(w, answer(Some(e)));
            return;
        }
    };
    if let Err(why) = skin::served(&id, p, &bytes) {
        post(w, answer(Some(why)));
        return;
    }
    post_blob(w, &answer(None), &bytes, mime(&p.file));
}

/// The person's skin library (`Event::SkinLibrary`, by `ngfxe_app_shell::skinedit`'s rules for both hosts): the
/// packages, the drafts, the bytes they take, and the running phone's looks fitted again to it.
pub async fn library(w: &Shared) {
    let Some(store) = w.borrow().store.clone() else {
        return;
    };
    let installed = Rc::clone(&w.borrow().skins);
    let drafts = stored::drafts(&store).await;
    let used = stored::used(&store).await;
    let mut l = skinedit::library(&installed, &drafts, used);
    let board = w.borrow().running_board.clone();
    l.running = board.and_then(|b| skinedit::running_skins(&b, &installed.packages));
    post(w, Event::SkinLibrary(Box::new(l)));
}

/// The package `id`: an imported one read from storage, a built-in one from the files the page sends beside the command
/// (`handles`, named by `paths`), held to the built-in manifest.
async fn package_of(store: &Store, id: &str, paths: &[String], handles: &[JsValue]) -> Result<Folder, String> {
    if !skin::BUILTIN.iter().any(|b| b.id == id) {
        return stored::read(store, id).await;
    }
    let mut given = Vec::new();
    for (i, h) in handles.iter().enumerate() {
        let name = paths.get(i).cloned().unwrap_or_else(|| files::name_of(h, ""));
        match files::read(h).await {
            Ok(bytes) => given.push((name, bytes)),
            Err(e) => return Err(format!("{name}: not read: {e}")),
        }
    }
    skinedit::built_in(id, given)
}

/// *Export* (`Command::SkinExport`): the skin `id` as a `.ngfxe-skin` download (`ngfxe-skin`'s zip of it as imported,
/// or as a built-in one ships, from the files the page sends: the same bytes).
pub async fn export(w: &Shared, id: &str, paths: &[String], handles: &[JsValue]) {
    let Some(store) = w.borrow().store.clone() else {
        return;
    };
    match package_of(&store, id, paths, handles)
        .await
        .and_then(|p| skinedit::export(&p))
    {
        Ok(bytes) => post_blob(
            w,
            &Event::Download {
                name: format!("{id}.{EXTENSION}"),
            },
            &bytes,
            "application/zip",
        ),
        Err(e) => post(w, Event::Notice(Notice::error(format!("Export skin: {e}")))),
    }
}

/// *Duplicate* (`Command::SkinDuplicate`): an imported skin read from storage, a built-in one from the files the page
/// sends beside the command (`handles`, named by `paths`), held to the built-in manifest; copied under `id` and `title`
/// and imported.
pub async fn duplicate(w: &Shared, d: Duplicate<'_>) {
    let Some(store) = w.borrow().store.clone() else {
        return;
    };
    let source = package_of(&store, d.from, d.paths, d.handles).await;
    let installed = Rc::clone(&w.borrow().skins);
    let mine = installed.ids();
    let copy = source
        .map_err(|words| Refusal { words, mine: false })
        .and_then(|p| skinedit::duplicate(&p, d.id, d.title, &mine, d.replace));
    let saved = match copy {
        Ok(p) => stored::install(&store, &p)
            .await
            .map(|_| ())
            .map_err(|words| Refusal { words, mine: false }),
        Err(r) => Err(r),
    };
    saved_as(w, &store, d.id, saved).await;
}

/// A duplicate asked for ([`duplicate`]).
pub struct Duplicate<'a> {
    /// The package copied.
    pub from: &'a str,
    /// The copy's id.
    pub id: &'a str,
    /// The copy's title.
    pub title: &'a str,
    /// The built-in package's files' names, in the order of `handles`.
    pub paths: &'a [String],
    /// The files beside the command.
    pub handles: &'a [JsValue],
    /// One of the person's packages with the id `id` replaced.
    pub replace: bool,
}

/// *Rename…* (`Command::SkinRename`): an installed package's title changed, its id and files kept.
pub async fn rename(w: &Shared, id: &str, title: &str) {
    let Some(store) = w.borrow().store.clone() else {
        return;
    };
    let saved = match stored::read(&store, id).await.map(|p| skinedit::renamed(&p, title)) {
        Ok(p) => stored::install(&store, &p).await.map(|_| ()),
        Err(e) => Err(e),
    }
    .map_err(|words| Refusal { words, mine: false });
    saved_as(w, &store, id, saved).await;
}

/// A package saved, or why not (`Event::SkinSaved`); once saved, the imported list, the library and a running phone's
/// looks follow.
async fn saved_as(w: &Shared, store: &Store, id: &str, saved: Result<(), Refusal>) {
    match saved {
        Ok(()) => {
            reload(w, store).await;
            post(
                w,
                Event::SkinSaved {
                    package: id.to_owned(),
                    error: None,
                    mine: false,
                    version: None,
                },
            );
            library(w).await;
        }
        Err(r) => post(
            w,
            Event::SkinSaved {
                package: id.to_owned(),
                error: Some(r.words),
                mine: r.mine,
                version: None,
            },
        ),
    }
}

/// A draft to keep ([`keep`]): `Command::SkinDraft`'s `keep` fields, and the files beside the command.
pub struct Keep<'a> {
    /// The draft's id.
    pub id: &'a str,
    /// The package it edits.
    pub package: Option<&'a str>,
    /// The document, its manifest's JSON text.
    pub manifest: Option<&'a str>,
    /// The editor's own block, JSON text.
    pub editor: Option<&'a str>,
    /// The new pictures, with their bytes.
    pub files: &'a [SkinFileBytes],
    /// The copies.
    pub copies: &'a [SkinFileCopy],
}

/// A draft kept (`Command::SkinDraft`'s `keep`, both hosts' rule: `skinedit::keep_record`, `skinedit::keepable`): its
/// new pictures the page's files beside the command, written whole with its record into its folder, timed now; its id
/// and time the answer (`Event::SkinDraftKept`), the library following; or its failure (a failed write leaves the
/// previous draft).
pub async fn keep(w: &Shared, k: Keep<'_>) {
    let Some(store) = w.borrow().store.clone() else {
        failed(w, NO_STORE);
        return;
    };
    let changed = js_sys::Date::now() as u64;
    let kept = match skinedit::brought(k.files).and_then(|pictures| {
        Ok((
            pictures,
            skinedit::keep_record(k.package, k.manifest, k.editor, changed, k.copies)?,
        ))
    }) {
        Ok((pictures, record)) => stored::keep_draft(&store, k.id, &record, &pictures).await,
        Err(e) => Err(e),
    };
    match kept {
        Ok(()) => {
            answer(
                w,
                Event::SkinDraftKept {
                    id: k.id.to_owned(),
                    changed,
                },
            );
            library(w).await;
        }
        Err(message) => failed(w, message),
    }
}

/// A draft read back for the page's editor (`Command::SkinDraft`'s `read`: `Event::SkinDraftRead`), or its failure.
pub async fn read_draft(w: &Shared, id: &str) {
    let Some(store) = w.borrow().store.clone() else {
        failed(w, NO_STORE);
        return;
    };
    match stored::read_draft(&store, id).await {
        Ok(d) => answer(w, Event::SkinDraftRead(Box::new(d))),
        Err(message) => failed(w, message),
    }
}

/// A draft discarded (`Command::SkinDraft`), the library following.
pub async fn discard(w: &Shared, id: &str) {
    let Some(store) = w.borrow().store.clone() else {
        return;
    };
    if let Err(e) = stored::discard(&store, id).await {
        post(w, Event::Notice(Notice::error(e)));
    }
    library(w).await;
}
