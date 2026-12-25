// SPDX-License-Identifier: MPL-2.0

//! A file as the command lines print it (`--json`): one object, `ngfxe.files.entry/1`
//! (`schemas/ngfxe.files.entry-1.schema.json`), the same from `ngfxe files list` and the firmware tools.

use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;

use ngfxe_media::{By, Kind};
use serde::Serialize;

use crate::{Entry, Mark};

/// The schema every object names.
pub const SCHEMA: &str = "ngfxe.files.entry/1";

/// A file as JSON.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Listed {
    /// [`SCHEMA`].
    pub schema: &'static str,
    /// Its id, the phone's own for a file of its FileManager.
    pub id: u32,
    /// Its path as the phone has it.
    pub path: String,
    /// Its size, bytes.
    pub size: u64,
    /// The size the phone recorded.
    pub recorded_size: Option<u32>,
    /// Its time by the phone's clock, which knows no time zone (`2004-12-07T18:03:00`).
    pub time: Option<String>,
    /// What it is.
    pub kind: Kind,
    /// What says so.
    pub kind_by: By,
    /// What keeps it: `file-manager`, `fat`, `drive` or `rom`.
    pub store: &'static str,
    /// The type its store gives it.
    pub store_type: Option<u32>,
    /// Its attributes, the store's bytes in hex.
    pub attributes: String,
    /// What else is known of it.
    pub marks: Vec<&'static str>,
    /// The checksum of its bytes, as the phone's own file service computes it.
    pub crc16: u16,
}

impl From<&Entry> for Listed {
    fn from(e: &Entry) -> Listed {
        Listed {
            schema: SCHEMA,
            id: e.id.0,
            path: e.path(),
            size: e.size,
            recorded_size: e.recorded_size,
            time: e.time.map(|t| {
                format!(
                    "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
                    t.year, t.month, t.day, t.hour, t.minute, t.second
                )
            }),
            kind: e.kind.kind,
            kind_by: e.kind.by,
            store: e.store.name(),
            store_type: e.store_type,
            attributes: e.attrs.to_string(),
            marks: e.marks.iter().map(Mark::name).collect(),
            crc16: e.crc16,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Store;

    /// The schema's words are the readers': a kind, a mark or a store added to one is missed in the other here.
    #[test]
    fn the_schema_lists_the_readers_words() {
        let schema = include_str!("../../../../../../schemas/ngfxe.files.entry-1.schema.json");
        let v: serde_json::Value = serde_json::from_str(schema).unwrap();
        let p = &v["properties"];
        let words = |v: &serde_json::Value| -> Vec<String> { serde_json::from_value(v["enum"].clone()).unwrap() };
        assert_eq!(p["schema"]["const"], SCHEMA);
        assert_eq!(words(&p["kind"]), Kind::ALL.map(Kind::name));
        assert_eq!(words(&p["marks"]["items"]), Mark::ALL.map(Mark::name));
        assert_eq!(
            words(&p["store"]),
            [Store::FileManager, Store::Fat, Store::Drive, Store::Rom].map(Store::name)
        );
        let by = [By::Magic, By::StoreType, By::Extension].map(|b| serde_json::to_value(b).unwrap());
        assert_eq!(p["kind_by"]["enum"], serde_json::Value::from(by.to_vec()));
    }
}
