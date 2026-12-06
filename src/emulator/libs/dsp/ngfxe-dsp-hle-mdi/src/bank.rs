// SPDX-License-Identifier: MPL-2.0

//! The bank the DSP shares with the MCU, as the DSP reads it: its map — the MCU writes it from byte `0x000C0120`, the
//! DSP sees it as 16-bit words from `0x0090` up, word `w` at MCU byte `0x000C0120 + (w − 0x90) × 2` (the MCU's own
//! conversion, `0x014515FC`, run backwards \[D\]), the bank ending at `0x000D0000` \[C\] — and the reader the
//! synthesiser takes its words through (the bank-peek back door: a peek of the MCU's view). Below both the synthesiser
//! ([`crate::synth`]) and the MIDI player's dialogue over it ([`crate::midi`]).

use ngfxe_dsp::ports::McuPeek;

/// MCU address of DSP word [`SHM_DSP`].
pub const SHM_MCU: u32 = 0x000C_0120;
/// The first DSP word of the shared bank.
pub const SHM_DSP: u32 = 0x0090;
/// One past the bank.
pub const SHM_END: u32 = 0x000D_0000;

/// MCU address of DSP word `w`, or 0 outside the shared bank.
#[must_use]
pub fn shm_mcu(w: u32) -> u32 {
    if w < SHM_DSP {
        return 0;
    }
    let a = u64::from(SHM_MCU) + u64::from(w - SHM_DSP) * 2;
    if a < u64::from(SHM_END) { a as u32 } else { 0 }
}

/// The shared bank as the DSP reads it: 16-bit words, big-endian, word `w` at MCU address
/// `0x000C0120 + (w − 0x90) · 2` ([`shm_mcu`]).
pub(crate) trait Bank {
    /// Word `w`; 0 outside the bank.
    fn word(&self, w: u32) -> u16;
    /// Words from `w`; 0 past the bank.
    fn words(&self, w: u32, out: &mut [u16]) {
        for (k, o) in out.iter_mut().enumerate() {
            *o = self.word(w.wrapping_add(k as u32));
        }
    }
    /// Two words from `w`, high first.
    fn dword(&self, w: u32) -> i32 {
        (u32::from(self.word(w)) << 16 | u32::from(self.word(w.wrapping_add(1)))).cast_signed()
    }
    /// Byte `off` from word `w`'s high byte.
    fn byte(&self, w: u32, off: u32) -> u8 {
        let x = self.word(w.wrapping_add(off >> 1));
        if off & 1 == 0 { (x >> 8) as u8 } else { x as u8 }
    }
}

/// A [`McuPeek`] as [`Bank`].
pub(crate) struct BankView<'a, B: McuPeek + ?Sized>(pub(crate) Option<&'a B>);

impl<B: McuPeek + ?Sized> Bank for BankView<'_, B> {
    // out of line: the synthesiser reads the bank word by word from many places (the web module's size)
    #[inline(never)]
    fn word(&self, w: u32) -> u16 {
        let a = shm_mcu(w & 0xFFFF);
        let mut b = [0u8; 2];
        if a == 0 || !self.0.is_some_and(|p| p.peek(a, &mut b)) {
            return 0;
        }
        u16::from_be_bytes(b)
    }

    // out of line too: the record's, the instrument's and the samples' reads share it (the web module's size)
    #[inline(never)]
    fn words(&self, w: u32, out: &mut [u16]) {
        let a = shm_mcu(w & 0xFFFF);
        let end = u64::from(a) + 2 * out.len() as u64;
        let mut buf = [0u8; 512];
        if a != 0
            && end <= u64::from(SHM_END)
            && out.len() <= 256
            && let Some(p) = self.0
        {
            let b = &mut buf[..2 * out.len()];
            if p.peek(a, b) {
                for (o, c) in out.iter_mut().zip(b.chunks_exact(2)) {
                    *o = u16::from_be_bytes([c[0], c[1]]);
                }
                return;
            }
        }
        for (k, o) in out.iter_mut().enumerate() {
            *o = self.word(w.wrapping_add(k as u32));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_bank_is_word_addressed() {
        // the layer-1 device test's first four MIDI checks
        assert_eq!(shm_mcu(0x0090), 0x000C_0120);
        assert_eq!(shm_mcu(0x008F), 0);
        assert_eq!(shm_mcu(0x7FFF), 0x000C_FFFE);
        assert_eq!(shm_mcu(0x8000), 0, "past the bank");
    }
}
