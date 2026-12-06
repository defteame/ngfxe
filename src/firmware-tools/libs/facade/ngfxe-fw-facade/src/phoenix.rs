// SPDX-License-Identifier: MPL-2.0

//! A Phoenix flash file parsed, with its bytes ([`FlashFile`]): its CPU space flattened, its data runs and its erase
//! areas. The parse entry point for any Phoenix file (a DCT-4, TIKU or WD2 MCU image, a window, a content image, a BB5
//! file) for the census, identify, the sets and the windows, and what [`crate::decrypt`] decrypts.

use std::sync::Arc;

use ngfxe_bytes::{Memory, Source};
use ngfxe_fmt_phoenix::Phoenix;
use ngfxe_fw_core::{Error, Limits};

/// A Phoenix flash file, parsed, with its bytes.
#[derive(Clone, Debug)]
pub struct FlashFile {
    /// The file.
    pub bytes: Vec<u8>,
    /// Its model.
    pub model: Phoenix,
}

impl FlashFile {
    /// Parses `bytes` as a Phoenix file under the caller's `limits`.
    ///
    /// # Errors
    /// The parser's.
    pub fn parse(bytes: Vec<u8>, limits: &Limits) -> Result<FlashFile, Error> {
        let model = Phoenix::parse(&bytes, limits)?;
        Ok(FlashFile { bytes, model })
    }

    /// The CPU space's base address and its flattened bytes (holes and gaps `0xFF`).
    ///
    /// # Errors
    /// [`Error::InvalidArg`] for a container without a CPU space; what reading the space fails with.
    pub fn flash_cpu(&self) -> Result<(u32, Source), Error> {
        let v = self.model.cpu().ok_or(Error::InvalidArg {
            what: "a container without a CPU address space",
        })?;
        let base = u32::try_from(v.base).map_err(|_| Error::InvalidArg {
            what: "a CPU space above 4 GiB",
        })?;
        let file: Source = Arc::new(Memory::new(self.bytes.clone()));
        Ok((base, v.source(&file)?))
    }

    /// The CPU space flattened.
    ///
    /// # Errors
    /// As [`FlashFile::flash_cpu`].
    pub fn flash_cpu_bytes(&self) -> Result<(u32, Vec<u8>), Error> {
        let (base, src) = self.flash_cpu()?;
        Ok((base, crate::package::source_bytes(&src)?))
    }

    /// The CPU space's data runs as flash address ranges (`[start, end)`).
    #[must_use]
    pub fn cpu_runs(&self) -> Vec<core::ops::Range<u32>> {
        let Some(v) = self.model.cpu() else {
            return Vec::new();
        };
        v.runs
            .iter()
            .filter_map(|r| {
                let s = u32::try_from(v.base.checked_add(r.range.start)?).ok()?;
                let e = u32::try_from(v.base.checked_add(r.range.end)?).ok()?;
                Some(s..e)
            })
            .collect()
    }

    /// The `C8` erase areas, inclusive.
    #[must_use]
    pub fn erase_areas(&self) -> Vec<(u32, u32)> {
        self.model.erase_areas()
    }
}
