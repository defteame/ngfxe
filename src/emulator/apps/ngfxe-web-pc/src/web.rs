// SPDX-License-Identifier: MPL-2.0

//! The PC module's exports (wasm32), called by `@ngfxe/core`'s content layer
//! (`src/emulator/libs/app/ngfxe-core/src/content/layer.ts`), which hands [`VirtualPc::exchange`] to the machine module
//! as the hook its driver calls once a slice.

use std::time::Duration;

use js_sys::{Array, Object, Reflect, Uint8Array};
use ngfxe_app_model::content::cable::{LINKS, PcIdent, Seen};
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
    /// `pc_ident` spells them) and the links its board has (`links`: bit 0 FBUS, bit 1 IrDA, bit 2
    /// Bluetooth).
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(product: &str, version: &str, links: u8) -> VirtualPc {
        std::panic::set_hook(Box::new(|info| {
            web_sys::console::error_1(&JsValue::from_str(&format!("ngfxe PC module: {info}")));
        }));
        VirtualPc {
            m: PcModule::new(&PcIdent {
                product: product.to_owned(),
                version: version.to_owned(),
                links: [1, 2, 4].map(|b| links & b != 0),
            }),
        }
    }

    /// Queues files dropped or picked (`names[i]`'s bytes are `files[i]`, a `Uint8Array`; a JAD with its JAR), checked
    /// and planned, into `folder` where a person chose one (the protocol's `FolderHeld` as JSON). The phone's next slices
    /// install them.
    ///
    /// # Errors
    /// The folder does not read.
    pub fn add(&mut self, names: &Array, files: &Array, folder: Option<String>) -> Result<(), JsValue> {
        let folder: Option<FolderHeld> = folder
            .map(|f| serde_json::from_str(&f).map_err(|e| JsValue::from_str(&e.to_string())))
            .transpose()?;
        let files = names
            .iter()
            .zip(files.iter())
            .filter_map(|(n, f)| {
                let name = n.as_string()?;
                let bytes = f.dyn_into::<Uint8Array>().ok()?.to_vec();
                Some(ContentFile::new(&name, bytes))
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
    /// (nanoseconds) and step; the links whose cable the PC holds (`held`, the same bits); the phone's bytes
    /// and the notes on waiting work (string arrays) on each link; the links a restore re-plugged (`replugged`, the
    /// same bits); whether there is a SIM `card` in the phone. Returns `{ fbus, ir, bt, want, lines, busy }`: the PC's bytes
    /// for each link, the links it wants (the same bits, and three bits higher where it is there for the phone with no
    /// work), lines for the phone's log, and whether it has work left (then the machine module calls it again next slice).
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
        held: u8,
        fbus: &[u8],
        ir: &[u8],
        bt: &[u8],
        fbus_notes: &Array,
        ir_notes: &Array,
        bt_notes: &Array,
        replugged: u8,
        card: bool,
    ) -> Result<Object, JsValue> {
        let seen = |k: u8, bytes: &[u8], notes: &Array| Seen {
            held: held & k != 0,
            bytes: bytes.to_vec(),
            notes: strings(notes),
            replugged: replugged & k != 0,
        };
        let x = self.m.exchange(
            Duration::from_nanos(guest_ns),
            steps,
            &[seen(1, fbus, fbus_notes), seen(2, ir, ir_notes), seen(4, bt, bt_notes)],
            card,
        );
        let o = Object::new();
        Reflect::set(&o, &"fbus".into(), &Uint8Array::from(x.out[0].as_slice()))?;
        Reflect::set(&o, &"ir".into(), &Uint8Array::from(x.out[1].as_slice()))?;
        Reflect::set(&o, &"bt".into(), &Uint8Array::from(x.out[2].as_slice()))?;
        let bits = |l: [bool; LINKS]| (0..).zip(l).fold(0u8, |b, (k, on)| b | (u8::from(on) << k));
        Reflect::set(
            &o,
            &"want".into(),
            &JsValue::from(bits(x.want) | (bits(x.there) << LINKS)),
        )?;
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

    /// Deletes files of the phone (the protocol's `FileHeld`s as JSON), between the installs.
    ///
    /// # Errors
    /// The files do not read.
    pub fn delete_files(&mut self, files: &str) -> Result<(), JsValue> {
        // the reason without the text it was found in: that has a person's names
        let files: Vec<FileHeld> =
            serde_json::from_str(files).map_err(|_| JsValue::from_str("the files to delete did not read"))?;
        self.m.delete_files(files);
        Ok(())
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
