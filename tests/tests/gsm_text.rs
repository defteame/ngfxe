// SPDX-License-Identifier: MPL-2.0

//! The PC's and the network's GSM text agree: deliberate copies, one in each layer that may not reach the other
//! (`ngfxe-pc` is `wire`, `ngfxe-gsm` is `radio`), held equal here on generated inputs.
//!
//! - GSM 03.38 packed septets: the PC's `fbus::decode::unpack_gsm7` gives the default alphabet, the network's
//!   `ie::gsm7_unpack` its ASCII form (`ascii_form`), on inputs both take (the network's reader expects every septet's
//!   octets; the PC's stops at the end of its bytes).
//! - GSM 04.08 BCD numbers: the PC's `gsm_number` and the network's `sms::addr_decode` (an RP address, its first octet
//!   counting the octets after it) give the same digits, `+` first for an international number.

use ngfxe_gsm::{ie, sms};
use ngfxe_pc::fbus::decode::{GSM7, gsm_number, unpack_gsm7};
use ngfxe_testkit::Rng;

/// The network's form of the PC's character: itself where it is ASCII and not the escape, `'?'` elsewhere.
fn ascii_form(c: char) -> u8 {
    if c.is_ascii() && c != '\x1b' { c as u8 } else { b'?' }
}

/// The network's reading of `septets` septets of `packed`, without its NUL.
fn network_text(packed: &[u8], septets: usize) -> Vec<u8> {
    let mut out = vec![0u8; septets + 1];
    let n = ie::gsm7_unpack(packed, septets as u32, &mut out) as usize;
    assert_eq!(n, septets, "every septet read");
    out.truncate(n);
    out
}

#[test]
fn each_septet_reads_alike() {
    for g in 0..128u8 {
        let pc: Vec<char> = unpack_gsm7(&[g], 1).chars().collect();
        assert_eq!(pc, [GSM7.chars().nth(usize::from(g)).unwrap()], "septet {g:#04x}");
        assert_eq!(
            network_text(&[g], 1),
            [ascii_form(pc[0])],
            "septet {g:#04x}: the PC reads {:?}",
            pc[0]
        );
    }
}

#[test]
fn packed_text_reads_alike() {
    let mut rng = Rng::salted(0x6773_6d37, 1);
    for _ in 0..2000 {
        let len = rng.below(48) as usize;
        let packed = rng.bytes(len);
        let septets = rng.below((packed.len() * 8 / 7 + 1) as u64) as usize;
        let pc = unpack_gsm7(&packed, septets);
        assert_eq!(pc.chars().count(), septets, "{packed:02x?}");
        let want: Vec<u8> = pc.chars().map(ascii_form).collect();
        assert_eq!(
            network_text(&packed, septets),
            want,
            "{septets} septet(s) of {packed:02x?}"
        );
    }
    // ASCII text packed by the network reads back the same on the PC
    let text = b"Hello, world? 0123456789 @$_ (#%&*+-./:;<=>)\r\n";
    let mut packed = [0u8; 64];
    let (octets, septets) = ie::gsm7_pack(text, &mut packed);
    assert_eq!(
        unpack_gsm7(&packed[..octets as usize], septets as usize).as_bytes(),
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
