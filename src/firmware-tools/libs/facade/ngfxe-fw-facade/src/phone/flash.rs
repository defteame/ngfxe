// SPDX-License-Identifier: MPL-2.0

//! A phone's flash as the tables, the structure and the compare read it: its NOR and, where it has one, its NAND, each its
//! own node. The 6230 keeps its Gallery in a NAND beside its NOR; a file of either names the other by its own name with the
//! other's ending (`final.nor` and `final.nand`), and either may be open alone.

use ngfxe_fw_core::Error;
use ngfxe_fw_media::{Layout, Media, Store};

use super::{ALL, CNT, DCT4_NOR, FM, unread, view_path};

/// A phone's memories, one after the other: the NOR's bytes, then the NAND's.
#[derive(Debug)]
pub struct Flash {
    /// The bytes of both.
    pub bytes: Vec<u8>,
    /// The NOR's node, where it is open.
    pub nor: Option<String>,
    /// The NAND's node, and where its bytes start.
    pub nand: Option<(String, usize)>,
}

impl Flash {
    /// The memories of a phone whose NOR is at `nor` and NAND at `nand`, as far as they are open.
    #[must_use]
    pub fn of(nor: Option<(Vec<u8>, String)>, nand: Option<(Vec<u8>, String)>) -> Flash {
        let (mut bytes, nor) = nor.map_or((Vec::new(), None), |(b, p)| (b, Some(p)));
        let nand = nand.map(|(mut b, p)| {
            let at = bytes.len();
            bytes.append(&mut b);
            (p, at)
        });
        Flash { bytes, nor, nand }
    }

    /// The phone's node: its NOR's, else its NAND's.
    #[must_use]
    pub fn path(&self) -> &str {
        self.nor
            .as_deref()
            .or(self.nand.as_ref().map(|(p, _)| p.as_str()))
            .unwrap_or_default()
    }

    /// Its files.
    ///
    /// # Errors
    /// [`Error::Unsupported`] when no store in it is read.
    pub fn media(&self) -> Result<Media<'_>, Error> {
        let read = match self.nor {
            Some(_) => Media::open(&self.bytes),
            None => Media::open_nand(&self.bytes),
        };
        read.map_err(|e| unread(DCT4_NOR, &e))
    }

    /// Where the node at `path` starts in the bytes: the NOR at 0, the NAND after it.
    #[must_use]
    pub fn start_of(&self, path: &str) -> Option<u64> {
        if self.nor.as_deref() == Some(path) {
            return Some(0);
        }
        self.nand.as_ref().filter(|(p, _)| p == path).map(|(_, at)| *at as u64)
    }

    /// The node the files of `store` are under, and with `all` those that are no more too.
    #[must_use]
    pub fn base(&self, store: Store, all: bool) -> Option<String> {
        let arg = all.then_some(ALL);
        Some(match store {
            Store::FileManager => view_path(self.nor.as_deref()?, FM, arg),
            // a volume's files are under its bytes, opened; the 3220's is in its NOR
            _ => {
                let of = self.nand.as_ref().map(|(p, _)| p.as_str()).or(self.nor.as_deref())?;
                match arg {
                    Some(arg) => view_path(of, CNT, Some(arg)),
                    None => format!("{}!", view_path(of, CNT, None)),
                }
            }
        })
    }

    /// What the phone lacks of its memories, in words: the NAND's file where a little-endian NOR is open without it, the
    /// NOR's where a NAND is.
    #[must_use]
    pub fn missing(&self) -> Option<String> {
        let name = |path: &str, ending: &str| {
            let last = path.rsplit(['/', '\\']).next().unwrap_or(path);
            let stem = last.rsplit_once('.').map_or(last, |(s, _)| s);
            format!("{stem}.{ending}")
        };
        match (&self.nor, &self.nand) {
            (Some(nor), None) if Layout::little_endian(&self.bytes) => Some(format!(
                "This phone keeps its Gallery in a second memory, its NAND, which is not open. Open {} too.",
                name(nor, NAND_ENDING)
            )),
            (None, Some((nand, _))) => Some(format!(
                "This is the phone's NAND alone: its Gallery. Its Java apps, messages and records are in its NOR, which is not \
                 open. Open {} too.",
                name(nand, "nor")
            )),
            _ => None,
        }
    }
}

/// What a NAND's file is called after: `final.nand` beside `final.nor`.
pub const NAND_ENDING: &str = "nand";
