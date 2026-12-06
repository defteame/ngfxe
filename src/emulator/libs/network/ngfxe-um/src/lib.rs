// SPDX-License-Identifier: MPL-2.0

//! The radio boundary: [`AirL2`]; below it [`AirBurst`](burst::AirBurst), the samples' format
//! ([`IqFormat`](iq::IqFormat), [`Iq`](iq::Iq)), the GMSK burst modem and the level model.
//!
//! In HLE mode [`AirL2`] is where the network meets the phone: what reaches the handset's antenna, and what it
//! transmits, at the granularity a GSM layer 1 exchanges with layer 2 (one 23-octet block per logical-channel block
//! period, 3GPP TS 45.002 clause 7; the FCCH/SCH pair a receiver synchronises on; the 8-bit access burst on the RACH).
//! HLE mode's layer-1 model (`ngfxe-dsp-hle-mdi`) calls it and the virtual network (`ngfxe-vnet`) implements it. In LLE
//! mode the network meets the phone below it, at the radio interface: the burst front end (`ngfxe-bts`) sends each
//! downlink burst as the complex baseband samples the phone's MFI hands its DSP, on the carrier and at the gain the
//! firmware sets in the RF chip, and hears the samples the DSP transmits; the phone's own DSP code modulates,
//! demodulates and decodes them.
//!
//! **Time.** The network owns the frame clock, as a BTS does ([`AirL2::clock`]); a handset learns it from the SCH and
//! counts frames itself.
//!
//! **Lines.** [`AirL2::dl`], [`AirL2::ul`] and [`AirL2::rach`] take the caller's [`Effects`], so the network's `NET`
//! and `VNET` lines land in one stream with the DSP's, in call order.
//!
//! **Below [`AirL2`]**, for `ngfxe-bts` and `ngfxe-node-upp`'s LLE: [`burst`] (a burst of 45.002's bits per
//! `(ARFCN, TN, FN)`, either way), [`iq`] (complex baseband samples and their format, which the node binds to the
//! MFI's), [`modem`] (45.004's GMSK modulator in fixed point, a seeded noisy channel, and the reference receiver used
//! by the tests and by the network for a handset that modulates its own bursts), [`fixed`] (the integer mathematics
//! under them) and [`level`] (what a receiver measures of a burst's power: the level at the antenna, the samples'
//! energy, the noise floor and 45.008's RXLEV).

#![no_std]

pub mod burst;
pub mod fixed;
pub mod iq;
pub mod level;
pub mod modem;

use ngfxe_emu_core::Effects;

/// Octets in a layer-2 block (44.006 §5).
pub const BLOCK_BYTES: usize = 23;

/// What a receiver reads off a quiet carrier, in dBm; **\[S\]** a typical noise floor.
pub const NOISE_DBM: i32 = -110;

/// One layer-2 block.
pub type L2Block = [u8; BLOCK_BYTES];

pub use ngfxe_gsm::coding::pdtch::Cs;

/// Octets of the longest PDCH radio block, CS-4's (45.003 §5.1.4: 431 bits, 53 octets and 7 spare bits).
pub const PDCH_BYTES: usize = ngfxe_gsm::coding::pdtch::MAX_OCTETS;

/// A PDCH radio block in its coding scheme: the RLC/MAC block as 44.004 §7.6 gives it (CS-1 23 octets, CS-2 34, CS-3
/// 40, CS-4 54; the last octet's bits past the block 0), then zeros.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PdchBlock {
    /// The coding scheme.
    pub cs: Cs,
    /// The block's octets, zeros past [`Cs::octets`].
    pub octets: [u8; PDCH_BYTES],
}

impl Default for PdchBlock {
    /// A CS-1 block of zeros.
    fn default() -> Self {
        PdchBlock {
            cs: Cs::Cs1,
            octets: [0; PDCH_BYTES],
        }
    }
}

impl PdchBlock {
    /// A CS-1 block: a layer-2 block's 23 octets.
    #[must_use]
    pub fn cs1(l2: &L2Block) -> PdchBlock {
        let mut b = PdchBlock::default();
        b.octets[..BLOCK_BYTES].copy_from_slice(l2);
        b
    }

    /// The block's octets ([`Cs::octets`] of them).
    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        &self.octets[..self.cs.octets()]
    }

    /// A CS-1 block's 23 octets; `None` in another scheme.
    #[must_use]
    pub fn l2(&self) -> Option<L2Block> {
        (self.cs == Cs::Cs1).then(|| core::array::from_fn(|k| self.octets[k]))
    }
}

/// The logical channels this boundary carries (45.002 clause 3), stored as a `u8`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u8)]
pub enum UmChan {
    /// No channel.
    #[default]
    None = 0,
    /// BCCH norm on TS0 of the BCCH carrier.
    Bcch = 1,
    /// A CCCH block (PCH/AGCH) on TS0; `sub` = 0..8.
    Ccch = 2,
    /// SDCCH/8 subchannel `sub` on timeslot `tn`.
    Sdcch = 3,
    /// The SACCH on `tn`: the SACCH/8 of subchannel `sub`, or a TCH/F's SACCH/TF (sub 0).
    Sacch = 4,
    /// A FACCH/F block of the TCH/F on `tn`, stolen from speech (45.003 §4.2); no block (`dl` false, `ul` not
    /// called) means speech.
    Facch = 5,
    /// A PDTCH/PACCH radio block of the PDCH on `tn`, `sub` its number B0..B11 in the 52-multiframe: CS-1 one 23-octet
    /// RLC/MAC block (45.003 §5.1.1), CS-2 to CS-4 a [`PdchBlock`] ([`AirL2::pdch_dl`]).
    Pdch = 6,
}

/// One block on the air.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct UmBlock {
    /// The carrier.
    pub arfcn: u16,
    /// The timeslot.
    pub tn: u8,
    /// The logical channel.
    pub chan: UmChan,
    /// The subchannel or block number (per [`UmChan`]).
    pub sub: u8,
    /// The network frame number of the block's first burst.
    pub frame: u32,
}

/// The network's frame clock at a tick: the frame on the air and the tick it began at.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct AirClock {
    /// The frame number on the air.
    pub frame: u32,
    /// The machine tick that frame began at.
    pub start: u64,
}

/// The air interface at layer 2, as the handset's layer 1 calls it. The handset holds it by reference; `--net off` is
/// the caller's `None`.
pub trait AirL2 {
    /// Received power on `arfcn` at the handset's antenna, in dBm; an unused carrier reads the noise floor.
    fn rxlev(&self, arfcn: u16) -> i32;

    /// Frequency correction and synchronisation: the BSIC when a BCCH carrier (FCCH and SCH) is on `arfcn`, else
    /// `None`.
    fn sync(&self, arfcn: u16) -> Option<u8>;

    /// The frame on the air at machine tick `now`, and the tick it began at. It mutates: the network takes `now` as its
    /// time here, its only clock.
    fn clock(&mut self, now: u64) -> AirClock;

    /// Fills `l2` with the downlink block the network transmits in `b`; false: none (the handset decodes nothing).
    /// May print lines into `fx`.
    fn dl(&mut self, fx: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool;

    /// The handset transmits `l2` in uplink block `b`. May print lines into `fx`.
    fn ul(&mut self, fx: &mut Effects, b: &UmBlock, l2: &L2Block);

    /// Fills `blk` with the downlink PDCH radio block the network transmits in `b` ([`UmChan::Pdch`]), in the coding
    /// scheme it chooses, which a burst front end codes (45.003 §5.1); false: none. Defaults to the [`AirL2::dl`]
    /// block as CS-1.
    fn pdch_dl(&mut self, fx: &mut Effects, b: &UmBlock, blk: &mut PdchBlock) -> bool {
        let mut l2 = [0u8; BLOCK_BYTES];
        let got = self.dl(fx, b, &mut l2);
        *blk = PdchBlock::cs1(&l2);
        got
    }

    /// The handset transmits `blk` in uplink PDCH block `b`, as a burst front end decoded it. Defaults to passing a
    /// CS-1 block to [`AirL2::ul`] and dropping other schemes.
    fn pdch_ul(&mut self, fx: &mut Effects, b: &UmBlock, blk: &PdchBlock) {
        if let Some(l2) = blk.l2() {
            self.ul(fx, b, &l2);
        }
    }

    /// The handset sends an access burst with 8-bit content `ra` on the RACH of `arfcn` in `frame`. May print lines
    /// into `fx`.
    fn rach(&mut self, fx: &mut Effects, arfcn: u16, frame: u32, ra: u8);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_channel_codes_are_kept() {
        let codes = [
            UmChan::None,
            UmChan::Bcch,
            UmChan::Ccch,
            UmChan::Sdcch,
            UmChan::Sacch,
            UmChan::Facch,
            UmChan::Pdch,
        ]
        .map(|c| c as u8);
        assert_eq!(codes, [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!((BLOCK_BYTES, NOISE_DBM), (23, -110));
    }

    /// A network of CS-1 alone: the PDCH calls fall back on its `dl` and `ul`.
    #[test]
    fn a_cs1_network_serves_the_pdch_calls_through_dl_and_ul() {
        #[derive(Default)]
        struct Cs1 {
            /// How many blocks `ul` took, and the last.
            up: (u32, L2Block),
        }
        impl AirL2 for Cs1 {
            fn rxlev(&self, _: u16) -> i32 {
                NOISE_DBM
            }
            fn sync(&self, _: u16) -> Option<u8> {
                None
            }
            fn clock(&mut self, _: u64) -> AirClock {
                AirClock::default()
            }
            fn dl(&mut self, _: &mut Effects, b: &UmBlock, l2: &mut L2Block) -> bool {
                l2.fill(b.sub);
                b.sub != 0
            }
            fn ul(&mut self, _: &mut Effects, _: &UmBlock, l2: &L2Block) {
                self.up.0 += 1;
                self.up.1 = *l2;
            }
            fn rach(&mut self, _: &mut Effects, _: u16, _: u32, _: u8) {}
        }
        let mut n = Cs1::default();
        let mut fx = Effects::default();
        let b = UmBlock {
            chan: UmChan::Pdch,
            sub: 7,
            ..UmBlock::default()
        };
        let mut blk = PdchBlock::default();
        assert!(n.pdch_dl(&mut fx, &b, &mut blk));
        assert_eq!(
            (blk.cs, blk.as_slice(), blk.l2()),
            (Cs::Cs1, &[7u8; 23][..], Some([7; 23]))
        );
        assert!(blk.octets[23..].iter().all(|&x| x == 0));
        assert!(!n.pdch_dl(&mut fx, &UmBlock { sub: 0, ..b }, &mut blk));
        n.pdch_ul(&mut fx, &b, &PdchBlock::cs1(&[9; 23]));
        assert_eq!((n.up.0, n.up.1), (1, [9; 23]));
        let cs2 = PdchBlock {
            cs: Cs::Cs2,
            octets: [5; PDCH_BYTES],
        };
        assert_eq!((cs2.as_slice().len(), cs2.l2()), (34, None));
        n.pdch_ul(&mut fx, &b, &cs2);
        assert_eq!(n.up.0, 1, "a CS-2 block does not reach a CS-1 network");
    }
}
