// SPDX-License-Identifier: MPL-2.0

//! The wire's and the network's GSM text agree: deliberate copies, one in each layer that may not reach the other
//! (`ngfxe-phonet` and `ngfxe-pc` are `wire`, `ngfxe-gsm` is `radio`), held equal here on generated inputs.
//!
//! - GSM 03.38's two tables: `ngfxe_phonet::text`'s and the network's words' (`ngfxe_emu_core::sms`).
//! - GSM 03.38 packed septets: the network's `ie::gsm7_unpack` reads what `ngfxe_phonet::text::gsm7` does, from any
//!   septet on, on inputs both take (the network's reader expects every septet's octets; the wire's stops at the end of
//!   its bytes), but for a control character, which the network writes as `?`.
//! - GSM 04.08 BCD numbers: the PC's `gsm_number` and the network's `sms::addr_decode` (an RP address, its first octet
//!   counting the octets after it) give the same digits, `+` first for an international number.

use ngfxe_emu_core::sms::{GSM7, GSM7_MORE, sent};
use ngfxe_gsm::{ie, sms};
use ngfxe_pc::fbus::decode::gsm_number;
use ngfxe_phonet::text;
use ngfxe_testkit::Rng;

/// The network's reading of `septets` septets of `packed` from `first` on, without its NUL.
fn network_text(packed: &[u8], first: usize, septets: usize) -> String {
    let mut out = vec![0u8; 3 * septets + 1];
    let n = ie::gsm7_unpack(packed, first as u32, septets as u32, &mut out) as usize;
    out.truncate(n);
    String::from_utf8(out).unwrap()
}

/// The wire's, its control characters as the network writes them.
fn wire_text(packed: &[u8], first: usize, septets: usize) -> String {
    text::gsm7(packed, first, septets).chars().map(sent).collect()
}

#[test]
fn the_tables_are_one() {
    assert_eq!(text::GSM7, GSM7);
    assert_eq!(text::GSM7_MORE, GSM7_MORE);
}

#[test]
fn each_septet_reads_alike() {
    for g in 0..128u8 {
        assert_eq!(network_text(&[g], 0, 1), wire_text(&[g], 0, 1), "septet {g:#04x}");
        // after an escape
        let pair = [0x1B | g << 7, g >> 1];
        assert_eq!(network_text(&pair, 0, 2), wire_text(&pair, 0, 2), "0x1b {g:#04x}");
    }
}

#[test]
fn packed_text_reads_alike() {
    let mut rng = Rng::salted(0x6773_6d37, 1);
    for _ in 0..2000 {
        let len = rng.below(48) as usize;
        let packed = rng.bytes(len);
        let all = packed.len() * 8 / 7;
        let first = rng.below((all + 1) as u64) as usize;
        let septets = rng.below((all - first + 1) as u64) as usize;
        assert_eq!(
            network_text(&packed, first, septets),
            wire_text(&packed, first, septets),
            "{septets} septet(s) of {packed:02x?} from {first}"
        );
    }
    // ASCII text packed by the network reads back the same on the wire
    let text = b"Hello, world? 0123456789 @$_ (#%&*+-./:;<=>)\r\n";
    let mut packed = [0u8; 64];
    let (octets, septets) = ie::gsm7_pack(text, &mut packed);
    assert_eq!(
        text::gsm7(&packed[..octets as usize], 0, septets as usize).as_bytes(),
        text
    );
}

#[test]
fn numbers_read_alike() {
    let mut rng = Rng::salted(0x6273_6364, 2);
    let mut cases: Vec<Vec<u8>> = vec![
        vec![0],
        vec![1, 0x91],
        vec![1, 0x81],
        vec![5, 0x91, 0x51, 0x55, 0x21, 0x43],
    ];
    for _ in 0..2000 {
        let octets = rng.below((sms::ADDR_MAX / 2 + 1) as u64) as usize;
        let mut o = vec![(octets + 1) as u8, rng.u8()];
        // any semi-octet, the 0xF filler among them, anywhere
        o.extend(rng.bytes(octets));
        cases.push(o);
    }
    for o in cases {
        let mut num = [0u8; sms::ADDR_MAX + 2];
        let used = sms::addr_decode(&o, false, &mut num) as usize;
        assert_eq!(used, o.len(), "{o:02x?}: the whole address");
        let end = num.iter().position(|&b| b == 0).unwrap();
        assert_eq!(gsm_number(&o).as_bytes(), &num[..end], "{o:02x?}");
    }
}
