// SPDX-License-Identifier: MPL-2.0

//! **The streaming server's clip** (`--net stream=on`, `ngfxe_ipnet::stream`): the project's four test patterns one
//! after another ([`CLIP`]: counting pips, arpeggio, glide, keypad tones, 32 s), as built-in sounds the host gives
//! (never state).
//!
//! **The mode** \[S\]: the network sends the clip in the AMR mode its one packet-data timeslot carries in real time at
//! the PDCH's coding scheme ([`mode_for`]), as a server's rate adaptation would: CS-1 4.75 kbit/s, CS-2 7.95, CS-3 10.2,
//! CS-4 12.2; HLE mode, whose layer 1 takes CS-1 alone, 4.75. With 20 frames a packet the timeslot is loaded about
//! 78 %, 78 %, 82 % and 69 %, headers included. The mode is fixed for the run, as the scheme is.
//!
//! **Its sounds** are asked for once the phone has asked the server anything ([`crate::Vnet::far_wants`] beside the far end's),
//! well before the PLAY, and asked again after a load while it still lacks them. Each pattern's frames are stored in
//! 26.090's order, packed bit k as bit `k mod 8` of octet `k div 8`; the server takes them in RFC 4867's: 26.101's (45.003
//! §3.9.4.2's) order of importance, the first bit the most significant ([`rtp_frames`]).

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_gsm::coding::bits_of_octets;
use ngfxe_gsm::coding::tch_afs::{self, Mode as Afs};
use ngfxe_ipnet::stream::{Clip, Mode};
use ngfxe_sounds::{Codec as Stored, Item};
use ngfxe_um::Cs;

/// The clip: the project's four test patterns, one after another.
pub static CLIP: [&Item; 4] = [
    &ngfxe_sounds::CALLS_COUNTING_PIPS,
    &ngfxe_sounds::CALLS_ARPEGGIO,
    &ngfxe_sounds::CALLS_GLIDE,
    &ngfxe_sounds::CALLS_KEYPAD_TONES,
];

/// The AMR mode the clip goes in at the PDCH's coding scheme `cs`: the RTP mode, the stored frames and the channel
/// coder's mode (for the bits' order).
#[must_use]
pub const fn mode_for(cs: Cs) -> (Mode, Stored, Afs) {
    match cs {
        Cs::Cs1 => (Mode::AMR_4_75, Stored::Amr4_75, Afs::Afs4_75),
        Cs::Cs2 => (Mode::AMR_7_95, Stored::Amr7_95, Afs::Afs7_95),
        Cs::Cs3 => (Mode::AMR_10_2, Stored::Amr10_2, Afs::Afs10_2),
        Cs::Cs4 => (Mode::AMR_12_2, Stored::Amr12_2, Afs::Afs12_2),
    }
}

/// The clip at the scheme `cs`, nothing given: each pattern's frame count in the mode.
#[must_use]
pub fn clip_for(cs: Cs) -> Clip {
    let (mode, stored, _) = mode_for(cs);
    let counts: Vec<u32> = CLIP
        .iter()
        .map(|i| i.frames_of(stored).map_or(0, |f| f.count))
        .collect();
    Clip::new(mode, &counts)
}

/// The SHA-256 of each pattern's frames in the mode at `cs`, in the clip's order.
#[must_use]
pub fn wants(cs: Cs) -> [Option<[u8; 32]>; 4] {
    let (_, stored, _) = mode_for(cs);
    CLIP.map(|i| i.frames_of(stored).map(|f| f.sha256))
}

/// Stored frames (26.090's order, LSB first, [`Stored::octets`] each) as the server sends them: 26.101's order, the
/// first bit the most significant, padded to whole octets. `None` when `stored` is not whole frames.
#[must_use]
pub fn rtp_frames(stored: &[u8], codec: Stored, mode: Afs) -> Option<Arc<[u8]>> {
    let (bits, octets) = (codec.bits(), codec.octets());
    if bits != mode.bits() || !stored.len().is_multiple_of(octets) {
        return None;
    }
    let mut out = Vec::with_capacity(stored.len());
    let (mut s, mut d) = (vec![0u8; bits], vec![0u8; bits]);
    for f in stored.chunks_exact(octets) {
        bits_of_octets(f, &mut s);
        tch_afs::d_of_s(mode, &s, &mut d);
        let mut o = vec![0u8; octets];
        for (k, &b) in d.iter().enumerate() {
            o[k / 8] |= (b & 1) << (7 - k % 8);
        }
        out.extend_from_slice(&o);
    }
    Some(Arc::from(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each scheme's mode, its stored frames in every pattern, and the clip's length (the four patterns' frames, the same
    /// count in every mode).
    #[test]
    fn each_scheme_has_its_mode_and_every_pattern_its_frames() {
        for (cs, ft) in [(Cs::Cs1, 0), (Cs::Cs2, 5), (Cs::Cs3, 6), (Cs::Cs4, 7)] {
            let (mode, stored, afs) = mode_for(cs);
            assert_eq!(mode.ft, ft);
            assert_eq!(
                (usize::from(mode.bits), mode.octets()),
                (stored.bits(), stored.octets())
            );
            assert_eq!(afs.bits(), stored.bits());
            assert!(wants(cs).iter().all(Option::is_some), "{cs:?}: every pattern's frames");
            let c = clip_for(cs);
            assert_eq!(
                c.frames(),
                CLIP.iter().map(|i| i.frames_of(stored).unwrap().count).sum::<u32>()
            );
            assert_eq!(c.frames(), clip_for(Cs::Cs4).frames(), "{cs:?}");
        }
    }

    /// A stored frame's bits go to the server in 26.101's order, the first bit the most significant, the last octet
    /// padded with zeros: every bit set stays every bit set; at 12.2 s(1) is d(0), the first octet's top bit, and s(24)
    /// is d(15) (45.003 Table 7's second line), the second octet's last bit.
    #[test]
    fn the_bits_go_in_the_order_of_importance_most_significant_first() {
        for cs in [Cs::Cs1, Cs::Cs2, Cs::Cs3, Cs::Cs4] {
            let (_, stored, afs) = mode_for(cs);
            let all = vec![0xFFu8; stored.octets()];
            let out = rtp_frames(&all, stored, afs).unwrap();
            let spare = stored.octets() * 8 - stored.bits();
            assert!(out[..out.len() - 1].iter().all(|&b| b == 0xFF), "{cs:?}");
            assert_eq!(out[out.len() - 1], 0xFF << spare, "{cs:?}: the padding");
            assert_eq!(rtp_frames(&all[1..], stored, afs), None, "not whole frames");
        }
        let (_, stored, afs) = mode_for(Cs::Cs4);
        let one = |k: usize| {
            let mut f = vec![0u8; stored.octets()];
            f[k / 8] = 1 << (k % 8);
            rtp_frames(&f, stored, afs).unwrap()
        };
        assert_eq!((one(0)[0], one(0)[1..].iter().any(|&b| b != 0)), (0x80, false));
        assert_eq!((one(23)[1], one(23)[0]), (0x01, 0));
    }
}
