// SPDX-License-Identifier: MPL-2.0

//! Files the person picked or dropped, read in the core (the page hands over `File` handles and never reads a byte
//! itself) in blocks of 1 MiB (`BlobSource`'s block: 537 MB/s against 71 at 64 KiB \[C\]), written into storage as they
//! come, so a large file is never held twice. No more than a block is asked for at once, of a file read whole either
//! ([`whole`]). A dedicated worker reads with `FileReaderSync`; where there is none (Node), a blob's own
//! `arrayBuffer()` is awaited. What a probe's test driver sends may also be an `ArrayBuffer` or a typed array, taken as
//! it is.

use js_sys::{ArrayBuffer, Reflect, Uint8Array};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{Blob, File, FileReaderSync};

use crate::web::store::{SyncFile, js_err};

/// The block a file is read in.
pub const BLOCK: f64 = 1_048_576.0;

/// A file's name: a `File`'s own, else the last part of `path` (the name the page gave it).
#[must_use]
pub fn name_of(v: &JsValue, path: &str) -> String {
    v.dyn_ref::<File>().map_or_else(
        || {
            ngfxe_app_model::store::layout::name_of(path)
                .to_owned()
                .chars()
                .filter(|c| !c.is_control())
                .collect()
        },
        File::name,
    )
}

/// A file's size before a byte of it is read: a `File`'s or a `Blob`'s, a buffer's; `None` for something else.
#[must_use]
pub fn size_of(v: &JsValue) -> Option<u64> {
    if let Some(b) = v.dyn_ref::<Blob>() {
        return Some(b.size() as u64);
    }
    if let Some(buf) = v.dyn_ref::<ArrayBuffer>() {
        return Some(u64::from(buf.byte_length()));
    }
    ArrayBuffer::is_view(v).then(|| u64::from(Uint8Array::new(v).byte_length()))
}

/// `FileReaderSync`, where this scope has one.
fn reader() -> Option<FileReaderSync> {
    let has = Reflect::has(&js_sys::global(), &JsValue::from_str("FileReaderSync")).unwrap_or(false);
    if has { FileReaderSync::new().ok() } else { None }
}

/// The bytes of a blob of a block at most (read with `reader`, else awaited), in one read.
async fn blob_bytes(b: &Blob, reader: Option<&FileReaderSync>) -> Result<Vec<u8>, String> {
    if let Some(r) = reader {
        let buf = r.read_as_array_buffer(b).map_err(|e| js_err(&e))?;
        return Ok(Uint8Array::new(&buf).to_vec());
    }
    let buf = JsFuture::from(b.array_buffer()).await.map_err(|e| js_err(&e))?;
    Ok(Uint8Array::new(&buf).to_vec())
}

/// All the bytes of a blob, whatever its size, a block at a time (read with `reader`, else awaited): Safari's engine
/// refuses to read 128 MiB or more at once (`NotReadableError`; 27.3 on macOS \[C\]), and an exported 7710 or 9500 is
/// larger.
///
/// # Errors
/// The browser's.
pub async fn whole(b: &Blob, reader: Option<&FileReaderSync>) -> Result<Vec<u8>, String> {
    let size = b.size();
    if size <= BLOCK {
        return blob_bytes(b, reader).await;
    }
    let mut all = Vec::with_capacity(size as usize);
    let mut at = 0.0;
    while at < size {
        let end = (at + BLOCK).min(size);
        let part = b.slice_with_f64_and_f64(at, end).map_err(|e| js_err(&e))?;
        all.append(&mut blob_bytes(&part, reader).await?);
        at = end;
    }
    Ok(all)
}

/// A whole file's bytes: a `File` or `Blob`, an `ArrayBuffer`, a typed array.
///
/// # Errors
/// The browser's (the file went away, changed on disk, or is not readable), or something other than a file.
pub async fn read(v: &JsValue) -> Result<Vec<u8>, String> {
    if let Some(buf) = v.dyn_ref::<ArrayBuffer>() {
        return Ok(Uint8Array::new(buf).to_vec());
    }
    if ArrayBuffer::is_view(v) {
        return Ok(Uint8Array::new(v).to_vec());
    }
    let Some(b) = v.dyn_ref::<Blob>() else {
        return Err("not a file, a blob or a buffer".to_owned());
    };
    let name = v.dyn_ref::<File>().map(File::name).unwrap_or_default();
    whole(b, reader().as_ref())
        .await
        .map_err(|e| if name.is_empty() { e } else { format!("{name}: {e}") })
}

/// A file's first `n` bytes (all of it, where it holds fewer): a `File`'s or a `Blob`'s, read alone; a buffer's.
///
/// # Errors
/// As [`read`]'s.
pub async fn head(v: &JsValue, n: u32) -> Result<Vec<u8>, String> {
    let Some(b) = v.dyn_ref::<Blob>() else {
        let mut bytes = read(v).await?;
        bytes.truncate(usize::try_from(n).unwrap_or(usize::MAX));
        return Ok(bytes);
    };
    let part = b.slice_with_f64_and_f64(0.0, f64::from(n)).map_err(|e| js_err(&e))?;
    blob_bytes(&part, reader().as_ref()).await
}

/// Copies a file into an open storage file (cut to its size first), a block at a time; returns its size.
///
/// # Errors
/// The browser's or the storage's.
pub async fn copy_into(v: &JsValue, dst: &SyncFile) -> Result<u64, String> {
    let Some(b) = v.dyn_ref::<Blob>() else {
        // a buffer: whole
        let bytes = read(v).await?;
        dst.truncate(0)?;
        dst.write_at(0, &bytes)?;
        dst.flush_begun().await?;
        return Ok(bytes.len() as u64);
    };
    let r = reader();
    let size = b.size();
    dst.truncate(0)?;
    let mut at = 0.0;
    while at < size {
        let end = (at + BLOCK).min(size);
        let part = b.slice_with_f64_and_f64(at, end).map_err(|e| js_err(&e))?;
        let bytes = blob_bytes(&part, r.as_ref()).await?;
        dst.write_at(at as u64, &bytes)?;
        at = end;
    }
    dst.flush_begun().await?;
    Ok(size as u64)
}
