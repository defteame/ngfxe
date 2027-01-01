// SPDX-License-Identifier: MPL-2.0

//! The files the running phone sent to this computer (`ngfxe_app_model::content::received`), on the desktop: they are in
//! the virtual PC's module and in no phone's folder. The page is given one's bytes for its small picture and lets them go;
//! a save asks the person first, the host's dialog for one file's place or for a folder for several, and starts where
//! this phone's files went last. Nothing is written without that answer, and nothing that is there is written over
//! (`ngfxe_app_files::native::disk::save_given`).

use std::path::PathBuf;
use std::sync::Arc;

use ngfxe_app_files::native::disk::{Given, To, save_given};
use ngfxe_app_model::content::headset::HeadsetCmd;
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::received::{ID, Whole};
use ngfxe_app_proto::protocol::envelope::event_json;
use ngfxe_app_proto::protocol::{Event, FilesSaved};
use ngfxe_app_shell::native::dialogs::{Ask, Dialogs};
use ngfxe_app_shell::native::folders::PhoneDir;
use ngfxe_app_shell::native::savesfile;

use super::files::Asked;
use super::{Core, In};
use crate::native::blob_message;

/// Why there is nothing to save or show: the phone closed, or the file was let go.
const GONE: &str = "This file from the phone is no longer here";
/// Why there is no small picture (the page's word for it, `@ngfxe/preview`): this process decodes no file of a phone's.
const NOT_DECODED: &str = "kind";

/// Whether `id` is a file's that the phone sent.
pub(super) fn is(id: &str) -> bool {
    id.starts_with(ID)
}

impl Core {
    fn received(&self, id: &str) -> Option<Whole<'_>> {
        self.services.pc.as_ref()?.received().file(id)
    }

    /// The virtual PC made for a phone that sends files, as it starts: the phone finds it whenever its person looks for a
    /// computer. The next slice lends it the link.
    pub(super) fn pc_there(&mut self) {
        let Some(p) = self.phone.as_mut().filter(|p| p.face().sends.is_some()) else {
            return;
        };
        self.services.pc = Some(Box::new(PcModule::new(&p.pc_ident())));
        p.pc_wake();
    }

    fn running_slug(&self) -> Option<String> {
        Some(PhoneDir::new(PathBuf::from(self.phone.as_ref()?.dir())).slug())
    }

    /// `clear_received`.
    pub(super) fn clear_received(&mut self, ids: &[String]) {
        let Some(pc) = self.services.pc.as_mut() else { return };
        pc.clear_received(ids);
        if let Some(v) = pc.received_changed() {
            self.post(&Event::Received(Box::new(v)));
        }
    }

    /// `headset`: the headset is on the phone's air beside the virtual PC.
    pub(super) fn headset(&mut self, cmd: HeadsetCmd) {
        let Some(p) = self.phone.as_mut() else { return };
        let ident = p.pc_ident();
        let pc = self.services.pc.get_or_insert_with(|| Box::new(PcModule::new(&ident)));
        pc.headset(cmd);
        p.pc_wake();
        if let Some(v) = pc.headset_changed() {
            self.post(&Event::Headset(v));
        }
    }

    /// `file_bytes` of a file the phone sent.
    pub(super) fn received_bytes(&self, id: String, max: Option<u32>, picture: bool) {
        let answer = |id, mime, total, error| Event::FileBytes {
            key: String::new(),
            id,
            mime,
            total,
            error,
        };
        let Some(f) = self.received(&id) else {
            return self.post(&answer(id, None, None, Some(GONE.to_owned())));
        };
        if picture {
            return self.post(&answer(id, None, None, Some(NOT_DECODED.to_owned())));
        }
        let n = max.map_or(f.bytes.len(), |m| f.bytes.len().min(m as usize));
        let total = (n < f.bytes.len()).then_some(f.bytes.len() as u64);
        let e = answer(id, Some(f.kind.mime().to_owned()), total, None);
        self.services
            .outlet
            .frame(blob_message(&event_json(&e, self.serving), &f.bytes[..n]));
    }

    /// `save_files` of files the phone sent: where they go, asked of the host's dialog.
    pub(super) fn save_received(&mut self, ids: Vec<String>) {
        let names: Vec<String> = ids.iter().filter_map(|id| Some(self.received(id)?.name)).collect();
        let ask = match names.as_slice() {
            [] => return self.failed(GONE),
            [name] => Ask::save_file(name),
            several => Ask::save_files(several.len()),
        };
        let dir = self
            .running_slug()
            .and_then(|slug| savesfile::read(&self.roots.config, &slug));
        let ids = ids.into_iter().filter(|id| self.received(id).is_some()).collect();
        self.ask(Asked::Received(ids), Ask { dir, ..ask });
    }

    /// The dialog's answer: the files written there (none: given up, nothing written).
    pub(super) fn received_to(&mut self, ids: &[String], chosen: Option<PathBuf>) {
        let Some(chosen) = chosen else {
            return self.post(&Event::FilesSaved(Box::new(FilesSaved {
                cancelled: true,
                ..FilesSaved::default()
            })));
        };
        let given: Vec<Given> = ids
            .iter()
            .filter_map(|id| {
                let f = self.received(id)?;
                Some(Given {
                    name: f.name,
                    kind: f.kind,
                    bytes: f.bytes.to_vec(),
                })
            })
            .collect();
        if given.is_empty() {
            self.dialogs.dropped(&chosen);
            return self.failed(GONE);
        }
        // the dialog asked for a folder where there were several, whatever is still here of them
        let (to, folder) = if ids.len() == 1 {
            let beside = chosen.parent().map(ToOwned::to_owned);
            (To::File(chosen), beside)
        } else {
            (To::Folder(chosen.clone()), Some(chosen))
        };
        // a folder not remembered is asked for again: nothing lost
        if let (Some(slug), Some(folder)) = (self.running_slug(), folder.filter(|_| !self.owns_picks)) {
            let _ = savesfile::save(&self.roots.config, &slug, &folder);
        }
        let (me, req, dialogs) = (self.me.clone(), self.serving, Arc::clone(&self.dialogs));
        let owns = self.owns_picks;
        let spawned = std::thread::Builder::new()
            .name("ngfxe-received".to_owned())
            .spawn(move || {
                let _ = me.send(In::ReceivedSaved(save(given, &to, &*dialogs, owns).map(Box::new), req));
            });
        if spawned.is_err() {
            self.failed("Nothing saved: no thread to write the files");
        }
    }

    /// The files the phone sent written, or why not.
    pub(super) fn received_saved(&mut self, r: Result<Box<FilesSaved>, String>) {
        match r {
            Ok(saved) => self.post(&Event::FilesSaved(saved)),
            Err(why) => self.failed(why),
        }
    }
}

/// `given` written to `to`, and where that is a place of the app's own (`owns`) brought to where the person said.
fn save(given: Vec<Given>, to: &To, dialogs: &dyn Dialogs, owns: bool) -> Result<FilesSaved, String> {
    let (To::File(at) | To::Folder(at) | To::NewFolder(at) | To::Zip(at)) = to;
    if !owns {
        return save_given(given, to);
    }
    let mut saved = save_given(given, to).inspect_err(|_| dialogs.dropped(at))?;
    if saved.files == 0 {
        dialogs.dropped(at);
        saved.path = None;
        return Ok(saved);
    }
    let there = dialogs.written(at)?;
    saved.path = Some(there);
    Ok(saved)
}
