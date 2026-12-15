// SPDX-License-Identifier: MPL-2.0

//! The files module's exports (wasm32), called by `@ngfxe/core`'s files worker
//! (`src/emulator/libs/app/ngfxe-core/src/phone-files/run.ts`): one phone's files each.

use js_sys::{Array, Object, Reflect, Uint8Array};
use ngfxe_app_files::{About, Batch, Head, MadeFrom, Next, Reader, ZipOut};
use ngfxe_app_proto::protocol::{FileGroup, FilesSource, FilesState, PersonalData};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::{JsError, JsValue};

/// The binary's `main`: nothing to start (the worker makes a [`PhoneFiles`]), but calling it links this library's
/// exports into the binary.
pub fn main() {}

/// A value of the protocol by its name on the wire.
fn named<T: serde::de::DeserializeOwned>(name: &str) -> Result<T, JsError> {
    serde_json::from_value(serde_json::Value::from(name)).map_err(|e| JsError::new(&e.to_string()))
}

/// The phone's personal data from the protocol's JSON of it.
fn personal_of(json: Option<String>) -> Result<Option<PersonalData>, JsError> {
    // the reason without the text it was found in: that may be someone's
    json.map(|p| serde_json::from_str(&p).map_err(|_| JsError::new("the personal data did not read")))
        .transpose()
}

fn object(fields: &[(&str, JsValue)]) -> Object {
    let o = Object::new();
    for (name, v) in fields {
        let _ = Reflect::set(&o, &JsValue::from_str(name), v);
    }
    o
}

/// One phone's own files.
#[wasm_bindgen]
pub struct PhoneFiles {
    reader: Reader,
    about: About,
    batch: Option<(Batch, ZipOut)>,
}

#[wasm_bindgen]
impl PhoneFiles {
    /// The files of the phone the page calls `key`: its name, model and firmware, for an export's README and the names
    /// of what is saved.
    #[wasm_bindgen(constructor)]
    #[must_use]
    pub fn new(key: &str, name: &str, model: &str, firmware: &str) -> PhoneFiles {
        std::panic::set_hook(Box::new(|info| {
            web_sys::console::error_1(&JsValue::from_str(&format!("ngfxe files module: {info}")));
        }));
        PhoneFiles {
            reader: Reader::new(key),
            about: About {
                name: name.to_owned(),
                model: model.to_owned(),
                firmware: firmware.to_owned(),
                today: String::new(),
            },
            batch: None,
        }
    }

    /// The files that came with the phone, as its folder keeps them (`prebuilt.tsv`).
    pub fn prebuilt(&mut self, tsv: &str) {
        self.reader.prebuilt(tsv);
    }

    /// The files that came with the phone, read from the flash image it was made from: the text to keep for it. `factory`:
    /// the image is a die the factory made, all of whose files came with the phone; else an image brought in, whose
    /// files in a person's own folders are that person's.
    ///
    /// # Errors
    /// Why the image's files could not be read.
    pub fn prebuilt_of(&mut self, image: &[u8], factory: bool) -> Result<String, JsError> {
        let from = if factory {
            MadeFrom::Factory
        } else {
            MadeFrom::Elsewhere
        };
        self.reader.prebuilt_of(image, from).map_err(|e| JsError::new(&e))
    }

    /// What was read is no longer the phone's: `after_snapshot`, or `after_restart`. Or it has no file system: `ready`.
    ///
    /// # Errors
    /// Another word.
    pub fn dropped(&mut self, state: &str) -> Result<(), JsError> {
        self.reader.dropped(named::<FilesState>(state)?);
        Ok(())
    }

    /// The phone's flash could not be had, and why.
    pub fn failed(&mut self, why: &str) {
        self.reader.failed(why);
    }

    /// The phone's flash, or the blocks of it that changed (`ngfxe_app_files::Head`): `changed` is each block seen to
    /// change and the phone's own time then, in microseconds, one after the other.
    ///
    /// # Errors
    /// A source that is none.
    #[allow(
        clippy::too_many_arguments,
        reason = "the core's message passes each piece as it is, with no object to build and read"
    )]
    pub fn flash(
        &mut self,
        source: &str,
        at: Option<f64>,
        whole: bool,
        running: bool,
        paused: bool,
        followed: bool,
        guest_us: f64,
        blocks: Vec<u32>,
        changed: &[f64],
        bytes: Vec<u8>,
    ) -> Result<(), JsError> {
        let (pairs, _) = changed.as_chunks::<2>();
        let head = Head {
            source: named::<FilesSource>(source)?,
            at: at.map(|a| a as u64),
            whole,
            blocks,
            running,
            paused,
            followed,
            guest_us: guest_us as u64,
            changed: pairs.iter().map(|[b, us]| (*b as u32, *us as u64)).collect(),
        };
        self.reader.flash(head, bytes);
        Ok(())
    }

    /// The listing (the protocol's `FilesView` as JSON), when it changed since the last call.
    #[must_use]
    pub fn news(&mut self) -> Option<String> {
        self.reader.news().and_then(|v| serde_json::to_string(&v).ok())
    }

    /// A file's bytes for a preview: `{ bytes, type, total }`, at most `max` of its first ones, its media type, and its
    /// whole length where they are not all.
    ///
    /// # Errors
    /// The file is not in the listing.
    pub fn bytes(&self, id: &str, max: Option<u32>) -> Result<Object, JsError> {
        let (b, total) = self.reader.bytes(id, max).map_err(|e| JsError::new(&e))?;
        let mime = self.reader.held(id).map_or("", |h| h.kind.mime());
        Ok(object(&[
            ("bytes", Uint8Array::from(b).into()),
            ("type", mime.into()),
            ("total", total.map_or(JsValue::UNDEFINED, |t| (t as f64).into())),
        ]))
    }

    /// Begins a save of the files `ids`, and of `personal` data beside them (the protocol's `PersonalData` as JSON), on the
    /// person's day `today` (`2026-12-07`).
    ///
    /// # Errors
    /// Personal data that is not what the protocol says.
    pub fn save(&mut self, ids: Vec<String>, personal: Option<String>, today: &str) -> Result<(), JsError> {
        let personal = personal_of(personal)?;
        self.about.today = today.to_owned();
        let b = Batch::save(&self.reader, self.reader.key(), &ids, personal.as_ref(), &self.about);
        self.batch = Some((b, ZipOut::new()));
        Ok(())
    }

    /// Begins an export of the kinds `groups` (their names on the wire), with the files that came with the phone where
    /// `prebuilt` and the phone's `personal` data (the protocol's `PersonalData` as JSON), on the person's day `today`.
    ///
    /// # Errors
    /// A kind that is none, or personal data that is not what the protocol says.
    pub fn export(
        &mut self,
        groups: Vec<String>,
        prebuilt: bool,
        personal: Option<String>,
        today: &str,
    ) -> Result<(), JsError> {
        let personal = personal_of(personal)?;
        self.about.today = today.to_owned();
        let groups = groups
            .iter()
            .map(|g| named::<FileGroup>(g))
            .collect::<Result<Vec<_>, _>>()?;
        let b = Batch::export(
            &self.reader,
            self.reader.key(),
            &groups,
            prebuilt,
            personal.as_ref(),
            &self.about,
        );
        self.batch = Some((b, ZipOut::new()));
        Ok(())
    }

    /// The next step of the save or export: `{ parts }`, the file's next bytes (a file alone as it is, several as a
    /// zip); `{ waiting: true, paused }`, only files the phone is still writing are left (asked again once its flash
    /// came, or given up, at once where the phone is paused); `{ parts, name, type }`, its last bytes, what it is called
    /// and its media type.
    ///
    /// # Errors
    /// None was begun, or the archive would pass 4 GiB.
    #[wasm_bindgen(js_name = next)]
    pub fn next_step(&mut self) -> Result<Object, JsError> {
        let (b, zip) = self.batch.as_mut().ok_or_else(|| JsError::new("no save was begun"))?;
        let parts = Array::new();
        let give = |p: &[u8]| {
            parts.push(&Uint8Array::from(p));
        };
        // a paused phone writes nothing on: there is nothing to wait for
        let waits = object(&[("waiting", true.into()), ("paused", self.reader.paused().into())]);
        let alone = b.only().cloned();
        let step = b.next(&self.reader);
        // one file, not an archive of one
        if let Some(i) = alone {
            return Ok(match step {
                Next::File(_, d) => {
                    give(d);
                    object(&[
                        ("parts", parts.into()),
                        ("name", i.path.as_str().into()),
                        ("type", i.kind.mime().into()),
                    ])
                }
                Next::Made(f) => {
                    give(&f.bytes);
                    object(&[
                        ("parts", parts.into()),
                        ("name", i.path.as_str().into()),
                        ("type", i.kind.mime().into()),
                    ])
                }
                Next::Waiting => waits,
                Next::Done => object(&[("parts", parts.into()), ("name", JsValue::NULL)]),
            });
        }
        let refused = |e: String| JsError::new(&e);
        Ok(match step {
            Next::File(i, d) => {
                give(&zip.file(&i.path, d, i.time.as_ref()).map_err(refused)?);
                give(d);
                object(&[("parts", parts.into())])
            }
            Next::Made(f) => {
                give(&zip.file(&f.path, &f.bytes, None).map_err(refused)?);
                give(&f.bytes);
                object(&[("parts", parts.into())])
            }
            Next::Waiting => waits,
            Next::Done => {
                give(&zip.finish().map_err(refused)?);
                object(&[
                    ("parts", parts.into()),
                    ("name", format!("{}.zip", b.name).into()),
                    ("type", "application/zip".into()),
                ])
            }
        })
    }

    /// The files still being written are left out of the save, with the reason.
    pub fn give_up(&mut self) {
        if let Some((b, _)) = self.batch.as_mut() {
            b.give_up(&self.reader);
        }
    }

    /// How far the save is (the protocol's `FilesSaving` as JSON).
    #[must_use]
    pub fn progress(&self) -> Option<String> {
        self.batch
            .as_ref()
            .and_then(|(b, _)| serde_json::to_string(&b.progress()).ok())
    }

    /// The save is over, written as `name` or `cancelled`: what it did (the protocol's `FilesSaved` as JSON).
    pub fn end(&mut self, name: &str, cancelled: bool) -> Option<String> {
        let (b, _) = self.batch.take()?;
        serde_json::to_string(&b.saved(name, None, cancelled)).ok()
    }
}
