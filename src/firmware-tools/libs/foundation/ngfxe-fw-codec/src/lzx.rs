// SPDX-License-Identifier: MPL-2.0

//! MS-CAB LZX: only the InstallShield engine cabinets (`engine32.cab`, LZX:21) use it, never Nokia payload; 84/84
//! engine-cabinet members decode byte-identical to 7-Zip through `lzxd` 0.2.7. `lzxd` is std-only, so this module needs
//! the `lzx` feature; without it [`LzxDecoder::new`] answers [`CodecError::Unsupported`].
//!
//! `lzxd` asserts on some malformed inputs instead of returning an error, so each block runs under `catch_unwind`: a
//! malformed block becomes [`CodecError::Corrupt`] (and the decoder refuses further blocks) where the build unwinds; a
//! `panic = "abort"` build still aborts. The engine cabinets are decoded only on explicit request.

use ngfxe_fw_core::CodecId;

use crate::CodecError;

const CODEC: CodecId = CodecId::LZX;

/// The window sizes MS-CAB allows: `typeCompress >> 8 & 0x1F` in 15..=21.
pub const WINDOW_BITS: core::ops::RangeInclusive<u8> = 15..=21;

/// An LZX folder decoder: one per folder, blocks in order.
pub struct LzxDecoder {
    #[cfg(feature = "lzx")]
    inner: lzxd::Lzxd,
    produced: u64,
    failed: bool,
}

impl core::fmt::Debug for LzxDecoder {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("LzxDecoder")
            .field("produced", &self.produced)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl LzxDecoder {
    /// A decoder for a folder with a `2^window_bits`-byte window (15..=21).
    ///
    /// # Errors
    /// [`CodecError::BadParams`] for another window; [`CodecError::Unsupported`] without the `lzx` feature.
    pub fn new(window_bits: u8) -> Result<Self, CodecError> {
        if !WINDOW_BITS.contains(&window_bits) {
            return Err(CodecError::BadParams {
                codec: CODEC,
                what: "LZX window bits outside 15..=21",
            });
        }
        #[cfg(feature = "lzx")]
        {
            use lzxd::WindowSize;
            let ws = match window_bits {
                15 => WindowSize::KB32,
                16 => WindowSize::KB64,
                17 => WindowSize::KB128,
                18 => WindowSize::KB256,
                19 => WindowSize::KB512,
                20 => WindowSize::MB1,
                _ => WindowSize::MB2,
            };
            Ok(LzxDecoder {
                inner: lzxd::Lzxd::new(ws),
                produced: 0,
                failed: false,
            })
        }
        #[cfg(not(feature = "lzx"))]
        {
            Err(CodecError::Unsupported {
                codec: CODEC,
                missing_feature: Some("lzx"),
            })
        }
    }

    /// Decodes one CFDATA block to exactly `uncompressed` bytes (at most 32 KiB), delivered to `out`.
    ///
    /// # Errors
    /// [`CodecError::Corrupt`] on invalid data (and on every later call); [`CodecError::BadParams`] for a block
    /// above 32 KiB; whatever `out` returns.
    pub fn decode_block(
        &mut self,
        block: &[u8],
        uncompressed: u16,
        out: &mut dyn FnMut(&[u8]) -> Result<(), CodecError>,
    ) -> Result<(), CodecError> {
        if self.failed {
            return Err(CodecError::Corrupt {
                codec: CODEC,
                input_offset: 0,
                produced: self.produced,
            });
        }
        if usize::from(uncompressed) > 32 * 1024 {
            return Err(CodecError::BadParams {
                codec: CODEC,
                what: "cbUncomp above 32 KiB",
            });
        }
        #[cfg(feature = "lzx")]
        {
            let inner = &mut self.inner;
            let n = usize::from(uncompressed);
            let result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(move || {
                inner.decompress_next(block, n).map(<[u8]>::to_vec)
            }));
            match result {
                Ok(Ok(bytes)) if bytes.len() == n => {
                    self.produced = self.produced.saturating_add(bytes.len() as u64);
                    out(&bytes)
                }
                _ => {
                    self.failed = true;
                    Err(CodecError::Corrupt {
                        codec: CODEC,
                        input_offset: 0,
                        produced: self.produced,
                    })
                }
            }
        }
        #[cfg(not(feature = "lzx"))]
        {
            let _ = (block, out);
            Err(CodecError::Unsupported {
                codec: CODEC,
                missing_feature: Some("lzx"),
            })
        }
    }

    /// Output bytes so far.
    #[must_use]
    pub fn produced(&self) -> u64 {
        self.produced
    }
}
