// SPDX-License-Identifier: MPL-2.0

//! A compressed InstallShield file's chunk stream inflated whole by this crate's codec, for the test kit's reader
//! (`ngfxe_testkit::fw`), which shares no code with the parsers and so has no chunk codec of its own.

use ngfxe_fw_codec::{CodecError, is_chunk};
use ngfxe_fw_core::format::Container;
use ngfxe_fw_core::{CodecId, Error};
use ngfxe_testkit::fw::Reader;

/// Every chunk of `input` inflated, in order, each but the last to 32 KiB (as the VFS holds a chunked file).
pub(crate) fn inflate(input: &[u8]) -> Result<Vec<u8>, Error> {
    let refused = |e: CodecError| e.into_format_error(ngfxe_fmt_installer::ids::ISC, 0);
    let ranges = is_chunk::split_chunks(input).map_err(refused)?;
    let last = ranges.len().saturating_sub(1);
    let mut out = Vec::new();
    for (k, r) in ranges.into_iter().enumerate() {
        let rep = is_chunk::inflate_chunk(&input[r], &mut out).map_err(refused)?;
        if k < last && rep.produced != is_chunk::CHUNK_OUT {
            return Err(refused(CodecError::LengthMismatch {
                codec: CodecId::IS_CHUNK,
                expected: is_chunk::CHUNK_OUT as u64,
                actual: rep.produced as u64,
            }));
        }
    }
    Ok(out)
}

/// A reader of `c`'s entries as the VFS reads them, a chunked file inflated by this crate's codec.
pub(crate) fn reader(c: &dyn Container) -> Reader<'_> {
    Reader::new(c).chunks(&inflate)
}
