// SPDX-License-Identifier: MPL-2.0

//! The PC module's exports (wasm32), called by `@ngfxe/core`'s content layer
//! (`src/emulator/libs/app/ngfxe-core/src/content/layer.ts`), which hands [`VirtualPc::exchange`] to the machine module
//! as the hook its driver calls once a slice.

use std::time::Duration;

use js_sys::{Array, Object, Reflect, Uint8Array};
use ngfxe_app_model::content::cable::{LINKS, PcIdent, Seen, Upload};
use ngfxe_app_model::content::headset::HeadsetCmd;
use ngfxe_app_model::content::module::PcModule;
use ngfxe_app_model::content::{ContentFile, QueueCmd};
use ngfxe_app_model::files::{FileHeld, FolderHeld};
use ngfxe_app_model::personal::PersonalList;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsCast as _, JsValue};

/// The binary's `main`: nothing to start (the worker makes a [`VirtualPc`]), but calling it links this library's
/// exports into the binary.
pub fn main() {}

/// The strings of a JavaScript array (anything else skipped).
fn strings(a: &Array) -> Vec<String> {
    a.iter().filter_map(|v| v.as_string()).collect()
}

/// What a picture the phone uploads is told as ([`VirtualPc::exchange`]).
fn upload(told: &Array) -> Upload {
    let name = told.get(0).as_string().unwrap_or_default();
    let octets = |k: u32| told.get(k).as_f64().map_or(0, |n| n as u32);
    match (told.length(), told.get(1).dyn_into::<Uint8Array>()) {
        (2, Ok(data)) => Upload::Here {
            name,
            data: data.to_vec(),
        },
        (3, _) => Upload::Coming {
            name,
            done: octets(1),
            total: octets(2),
        },
        _ => Upload::Broken,
    }
}

/// A file for the page: `{ name, mime, bytes }`, and with `saved` (how many of the phone's files it holds, and their length)
/// `{ files, size }` beside them.
fn file(name: &str, mime: &str, bytes: &[u8], saved: Option<(u32, u64)>) -> Result<Object, JsValue> {
    let o = Object::new();
    Reflect::set(&o, &"name".into(), &JsValue::from_str(name))?;
    Reflect::set(&o, &"mime".into(), &JsValue::from_str(mime))?;
    Reflect::set(&o, &"bytes".into(), &Uint8Array::from(bytes))?;
    if let Some((files, size)) = saved {
        Reflect::set(&o, &"files".into(), &JsValue::from(files))?;
        // a length: far below what a double holds whole
        #[allow(
            clippy::cast_precision_loss,
            reason = "the bytes of files held in this module's memory"
        )]
        Reflect::set(&o, &"size".into(), &JsValue::from_f64(size as f64))?;
    }
    Ok(o)
}

/// One phone's virtual PC: the install flow, the reads of personal data, the files the phone sent and the engines.
#[wasm_bindgen]
pub struct VirtualPc {
    m: PcModule,
}

#[wasm_bindgen]
impl VirtualPc {
    /// The virtual PC of the running phone: its image's identity (`product`, `version`, as the machine module's
    /// `pc_ident` spells them), the links its board has (`links`: bit 0 FBUS, bit 1 IrDA, bit 2 Bluetooth, bit 3 USB)
    /// and whether its contacts are read from its `memory`.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(product: &str, version: &str, links: u8, memory: bool) -> VirtualPc {
        std::panic::set_hook(Box::new(|info| {
            web_sys::console::error_1(&JsValue::from_str(&format!("ngfxe PC module: {info}")));
        }));
        VirtualPc {
            m: PcModule::new(&PcIdent {
                product: product.to_owned(),
                version: version.to_owned(),
                links: core::array::from_fn(|k| links & (1 << k) != 0),
                memory,
            }),
        }
    }

    /// Queues files dropped or picked (`names[i]`'s bytes are `files[i]`, a `Uint8Array`, last changed at `dates[i]`,
    /// milliseconds since 1970, where that is a number; a JAD with its JAR), checked and planned, into `folder` where a
    /// person chose one (the protocol's `FolderHeld` as JSON). The phone's next slices install them.
    ///
    /// # Errors
    /// The folder does not read.
    pub fn add(&mut self, names: &Array, files: &Array, dates: &Array, folder: Option<String>) -> Result<(), JsValue> {
        let folder: Option<FolderHeld> = folder
            .map(|f| serde_json::from_str(&f).map_err(|e| JsValue::from_str(&e.to_string())))
            .transpose()?;
        let files = names
            .iter()
            .zip(files.iter())
            .enumerate()
            .filter_map(|(k, (n, f))| {
                let name = n.as_string()?;
                let bytes = f.dyn_into::<Uint8Array>().ok()?.to_vec();
                // a date before 1970 is none
                let date = dates.get(u32::try_from(k).ok()?).as_f64().filter(|d| *d >= 0.0);
                Some(ContentFile::new(&name, bytes).dated(date.map(|d| d as u64)))
            })
            .collect();
        let _ = self.m.add_into(files, folder.as_ref());
        Ok(())
    }

    /// A change to the queue (the protocol's `content` command's `cmd`, a `QueueCmd` as JSON): a route chosen, an item
    /// sent again or removed, the finished ones cleared.
    ///
    /// # Errors
    /// The command does not read.
    pub fn command(&mut self, json: &str) -> Result<(), JsValue> {
        let c: QueueCmd = serde_json::from_str(json).map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.m.command(c);
        Ok(())
    }

    /// One slice's exchange (`ngfxe_app_model::content::module::PcModule::exchange`): the machine's guest time
    /// (nanoseconds) and step; the links the phone can be met on (`live`, bits as the constructor's `links`) and those whose
    /// cable the PC holds (`held`, bits); the phone's `bytes` (a `Uint8Array` a link) and the `notes` on waiting work (an
    /// array of strings a link), both in the bits' order; the links a restore re-plugged (`replugged`, bits); whether there
    /// is a SIM `card` in the phone; the phone's Sync `service`, where the last exchange asked for it (`PcModule::lent`); the
    /// part of its flash that has its contacts (`memory`), where the last answer asked for it; and the pictures it `uploads`
    /// to the operator's picture server (an array each: name, octets here, octets in all; name, bytes; nothing: broken
    /// off). Returns
    /// `{ out, want, there, cable_in, cable_again, cable_free, sync_asks, sync_out, sync_back, memory, lines, busy }`: the
    /// PC's bytes for each link, the links it wants and those it is there on with no work (bits), whether the USB cable goes
    /// into the phone now, whether it goes out and in again because the phone has not noticed it, whether nothing needs it
    /// any more, what its Sync service has to do with the PC (`SyncTurn`: whether the next exchange brings a copy, whether
    /// the PC has one, what became of it), whether that part of the flash is wanted, lines for the phone's log, and whether
    /// it has work left (then the machine module calls it again next slice).
    ///
    /// # Errors
    /// Only if the result object cannot be written.
    #[allow(
        clippy::too_many_arguments,
        reason = "the machine module's hook passes each piece as it is, with no object to build and read"
    )]
    pub fn exchange(
        &mut self,
        guest_ns: u64,
        steps: u64,
        live: u8,
        held: u8,
        bytes: &Array,
        notes: &Array,
        replugged: u8,
        card: bool,
        service: Option<Vec<u8>>,
        memory: Option<Vec<u8>>,
        uploads: Option<Array>,
    ) -> Result<Object, JsValue> {
        if let Some(s) = service {
            self.m.lent(&s);
        }
        if let Some(memory) = &memory {
            self.m.memory(memory);
        }
        for u in uploads.iter().flat_map(Array::iter) {
            self.m.uploaded(upload(&Array::from(&u)));
        }
        let seen: [Seen; LINKS] = core::array::from_fn(|k| {
            let (at, bit) = (k as u32, 1 << k);
            Seen {
                live: live & bit != 0,
                held: held & bit != 0,
                bytes: bytes
                    .get(at)
                    .dyn_into::<Uint8Array>()
                    .map_or_else(|_| Vec::new(), |b| b.to_vec()),
                notes: notes
                    .get(at)
                    .dyn_into::<Array>()
                    .map_or_else(|_| Vec::new(), |n| strings(&n)),
                replugged: replugged & bit != 0,
            }
        });
        let x = self.m.exchange(Duration::from_nanos(guest_ns), steps, &seen, card);
        let o = Object::new();
        let out: Array = x.out.iter().map(|b| Uint8Array::from(b.as_slice())).collect();
        Reflect::set(&o, &"out".into(), &out)?;
        let bits = |l: [bool; LINKS]| l.iter().rev().fold(0_u8, |b, &l| (b << 1) | u8::from(l));
        Reflect::set(&o, &"want".into(), &JsValue::from(bits(x.want)))?;
        Reflect::set(&o, &"there".into(), &JsValue::from(bits(x.there)))?;
        Reflect::set(&o, &"cable_in".into(), &JsValue::from_bool(x.cable_in))?;
        Reflect::set(&o, &"cable_again".into(), &JsValue::from_bool(x.cable_again))?;
        Reflect::set(&o, &"cable_free".into(), &JsValue::from_bool(x.cable_free))?;
        Reflect::set(&o, &"sync_asks".into(), &JsValue::from_bool(x.sync.asks))?;
        Reflect::set(&o, &"sync_out".into(), &JsValue::from_bool(x.sync.out))?;
        if let Some(s) = x.sync.back {
            Reflect::set(&o, &"sync_back".into(), &Uint8Array::from(s.as_slice()))?;
        }
        Reflect::set(&o, &"memory".into(), &JsValue::from_bool(x.memory))?;
        let lines: Array = x.lines.iter().map(|l| JsValue::from_str(l)).collect();
        Reflect::set(&o, &"lines".into(), &lines)?;
        Reflect::set(&o, &"busy".into(), &JsValue::from_bool(self.m.busy()))?;
        Ok(o)
    }

    /// The queue for the page (the protocol's `ContentView` as JSON), when it changed since the last call.
    #[must_use]
    pub fn view(&mut self) -> Option<String> {
        self.m.view_changed().and_then(|v| serde_json::to_string(&v).ok())
    }

    /// Reads lists of the phone's personal data (the protocol's `PersonalList`s as JSON), between the installs.
    ///
    /// # Errors
    /// The lists do not read.
    pub fn read_personal(&mut self, lists: &str) -> Result<(), JsValue> {
        let lists: Vec<PersonalList> = serde_json::from_str(lists).map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.m.read_personal(&lists);
        Ok(())
    }

    /// Stops those reads.
    pub fn stop_personal(&mut self) {
        self.m.stop_personal();
    }

    /// How far those reads are (the protocol's `PersonalView` as JSON), when that changed since the last call.
    #[must_use]
    pub fn personal(&mut self) -> Option<String> {
        self.m.personal_changed().and_then(|v| serde_json::to_string(&v).ok())
    }

    /// The lists read since the last call (each the protocol's `PersonalFound` as JSON).
    #[must_use]
    pub fn personal_found(&mut self) -> Vec<String> {
        let found = self.m.personal_found();
        found.iter().filter_map(|f| serde_json::to_string(f).ok()).collect()
    }

    /// Deletes files and folders of the phone (the protocol's `FileHeld`s and `FolderHeld`s as JSON), between the installs.
    ///
    /// # Errors
    /// They do not read.
    pub fn delete_files(&mut self, files: &str, folders: &str) -> Result<(), JsValue> {
        // the reason without the text it was found in: that has a person's names
        let unread = |_| JsValue::from_str("the files to delete did not read");
        let files: Vec<FileHeld> = serde_json::from_str(files).map_err(unread)?;
        let folders: Vec<FolderHeld> = serde_json::from_str(folders).map_err(unread)?;
        self.m.delete_files(files, folders);
        Ok(())
    }

    /// Makes a folder `name` in a folder of the phone's (the protocol's `FolderHeld` as JSON).
    ///
    /// # Errors
    /// The folder does not read.
    pub fn make_folder(&mut self, into: &str, name: String) -> Result<(), JsValue> {
        let into: FolderHeld =
            serde_json::from_str(into).map_err(|_| JsValue::from_str("the folder to make one in did not read"))?;
        self.m.make_folder(into, name);
        Ok(())
    }

    /// What became of the folders to make since the last call (each the protocol's `FolderMade` as JSON).
    #[must_use]
    pub fn folders_made(&mut self) -> Vec<String> {
        let made = self.m.folders_made();
        made.iter().filter_map(|m| serde_json::to_string(m).ok()).collect()
    }

    /// Stops the delete.
    pub fn stop_delete(&mut self) {
        self.m.stop_delete();
    }

    /// The delete that waits or is under way (the protocol's `FilesDeleting` as JSON), when it moved since the last call.
    #[must_use]
    pub fn deleting(&mut self) -> Option<String> {
        self.m.files_deleting().and_then(|d| serde_json::to_string(&d).ok())
    }

    /// The deletes that ended since the last call (each the protocol's `FilesDeleted` as JSON).
    #[must_use]
    pub fn deleted(&mut self) -> Vec<String> {
        let ended = self.m.files_deleted();
        ended.iter().filter_map(|d| serde_json::to_string(d).ok()).collect()
    }

    /// Synchronises the phone's contacts and calendar with its operator's Sync service, over its cable, infrared or
    /// Bluetooth. `restart`: the person agreed to the restart it needs first. `air`: it is only made ready for its own Sync
    /// program. `over`: the link they chose (the protocol's `Via`).
    pub fn synchronise(&mut self, restart: bool, air: bool, over: Option<String>) {
        let over = over.and_then(|v| serde_json::from_value(serde_json::Value::String(v)).ok());
        self.m.synchronise(restart, air, over);
    }

    /// Stops that.
    pub fn stop_synchronise(&mut self) {
        self.m.stop_synchronise();
    }

    /// How it goes (the protocol's `PcSync` as JSON), when that changed since the last call.
    #[must_use]
    pub fn synchronised(&mut self) -> Option<String> {
        self.m.synchronised().and_then(|v| serde_json::to_string(&v).ok())
    }

    /// The files the phone sent (the protocol's `ReceivedView` as JSON), when they changed since the last call.
    #[must_use]
    pub fn received(&mut self) -> Option<String> {
        self.m.received_changed().and_then(|v| serde_json::to_string(&v).ok())
    }

    /// Lets files the phone sent go, by their ids (a string array).
    pub fn clear_received(&mut self, ids: &Array) {
        self.m.clear_received(&strings(ids));
    }

    /// The headset beside the phone comes, goes, or has its button pressed (the protocol's `HeadsetCmd` as JSON).
    ///
    /// # Errors
    /// The command does not read.
    pub fn headset(&mut self, cmd: &str) -> Result<(), JsValue> {
        let c: HeadsetCmd = serde_json::from_str(cmd).map_err(|e| JsValue::from_str(&e.to_string()))?;
        self.m.headset(c);
        Ok(())
    }

    /// How the headset stands (the protocol's `HeadsetView` as JSON), when that changed since the last call.
    #[must_use]
    pub fn headset_view(&mut self) -> Option<String> {
        self.m.headset_changed().and_then(|v| serde_json::to_string(&v).ok())
    }

    /// A file the phone sent, `{ name, mime, bytes }`: none where it is not here.
    ///
    /// # Errors
    /// Only if the result object cannot be written.
    pub fn received_file(&self, id: &str) -> Result<Option<Object>, JsValue> {
        let f = self.m.received().file(id);
        f.map(|f| file(&f.name, f.kind.mime(), f.bytes, None)).transpose()
    }

    /// Files the phone sent as one download, `{ name, mime, bytes, files, size }`: a file as it is, several in a zip named by
    /// `today` (`2026-12-25`); none where none of them is here.
    ///
    /// # Errors
    /// They are more than a zip holds.
    pub fn received_download(&self, ids: &Array, today: &str) -> Result<Option<Object>, JsValue> {
        let d = self.m.received().download(&strings(ids), today);
        d.map_err(|e| JsValue::from_str(&e))?
            .map(|d| file(&d.name, d.kind.mime(), &d.bytes, Some((d.files, d.size))))
            .transpose()
    }
}
