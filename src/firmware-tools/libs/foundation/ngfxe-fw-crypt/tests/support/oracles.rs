// SPDX-License-Identifier: MPL-2.0

//! No image oracle: every image fact is `Unverifiable`, so no MCU decrypt is ever `Supported` through it: the ladders
//! with nothing but their own oracles.

use ngfxe_fw_core::Verdict;
use ngfxe_fw_crypt::ImageOracles;
use ngfxe_fw_kb::ciphers::Oracle;

/// Every image fact `Unverifiable`.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct NoImageOracles;

impl ImageOracles for NoImageOracles {
    fn verdict(&self, _oracle: Oracle, _plain: &[u8], _base: u32) -> Verdict {
        Verdict::Unverifiable
    }
}
