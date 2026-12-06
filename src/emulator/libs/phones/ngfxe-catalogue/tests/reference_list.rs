// SPDX-License-Identifier: MPL-2.0

//! The four reference boards' machine configuration hashes and `--board list`, as recorded on the reference
//! implementation, reproduced.
//!
//! The hash is bytes 24..32 (little-endian) of the DR4T header of a one-step run per board (`--flash <die> --board <b>
//! --steps 1 --trace <file>`), and the same four values are FNV-1a-64 of the id strings computed independently; the
//! list is the stdout of `--board list`, CRLF turned into LF. No die byte is in either.

#![cfg(feature = "upp")] // the pinned entries are the upp family's

use ngfxe_catalogue::{CATALOGUE, machine_config_hash, machine_config_id};
use ngfxe_digest::fnv::fnv1a64_of;

/// (board, the id string hashed, the hash in the recorded trace header).
const CONFIG: &[(&str, &str, u64)] = &[
    ("rh20-0901", "rh20-0901+upp8m-v3.01b2+uemk-edge", 0xAE25_1094_E462_AE01),
    ("rh20-0910", "rh20-0910+upp8m-v3.5+uemk-edge", 0x7192_BCFA_DCC3_A5D1),
    ("rh20-0913", "rh20-0913+upp8m-v3.5+uemk-edge", 0x59E7_5BE9_3C9C_C98A),
    ("rm37", "rm37+upp8m-v2.2+uemk-4.4", 0x424E_1089_F663_3D2C),
];

#[test]
fn config_hashes_equal_the_recorded_ones() {
    for (board, id, hash) in CONFIG {
        let b = CATALOGUE.board(board).expect("registered");
        assert_eq!(machine_config_id(b), *id);
        assert_eq!(fnv1a64_of(id.as_bytes()), *hash, "{id}");
        assert_eq!(machine_config_hash(b), *hash, "{board}");
        let r = ngfxe_catalogue::resolve(&ngfxe_catalogue::FirmwareIdentity::default(), Some(board)).expect("resolves");
        assert_eq!(r.machine_config_hash(), *hash);
    }
    // every registered board is covered, and no two machines share a hash
    assert_eq!(CATALOGUE.reference().boards().count(), CONFIG.len());
}

/// `--board list`, as recorded.
const BOARD_LIST: &str = concat!(
    "  rh20-0901  Nokia 6220 (RH-20), HWID 0901\n",
    "             silicon upp8m-v3.01b2, companion uemk-edge\n",
    "             memory: NOR 16 MiB answering 00EC/22F0/00E4, SRAM 1024 KiB; one package, D450 4341501 \"COMBO 128M NOR + 8M SRAM TBGA48\" = K5U28818TM-TG90\n",
    "             legal for: RH-20 (its default), every build (no minimum MCU SW is documented)\n",
    "  rh20-0910  Nokia 6220 (RH-20), HWID 0910\n",
    "             silicon upp8m-v3.5, companion uemk-edge\n",
    "             memory: NOR 16 MiB answering 00EC/22F0/00E4, SRAM 1024 KiB; one package, D450 4341501 \"COMBO 128M NOR + 8M SRAM TBGA48\" = K5U28818TM-TG90\n",
    "             legal for: RH-20, every build (no minimum MCU SW is documented)\n",
    "  rh20-0913  Nokia 6220 (RH-20), HWID 0913 (the bench unit)\n",
    "             silicon upp8m-v3.5, companion uemk-edge\n",
    "             memory: NOR 16 MiB answering 00EC/22F8/701D, UtRAM 2048 KiB; one package, D450 4347029 \"COMBO 128M NOR + 16M UTRAM FBGA44\" = K5N28168TA-FE90\n",
    "             legal for: RH-20, every build (no minimum MCU SW is documented)\n",
    "  rm37       Nokia 6610i (RM-37), TB3\n",
    "             silicon upp8m-v2.2, companion uemk-4.4\n",
    "             memory: NOR 16 MiB answering 00EC/22F0/00E4, SRAM 1024 KiB; one package, D450 4341445 \"COMBO NMP DCT4 128M NOR + 8M SRAM\"\n",
    "             legal for: RM-37 (its default), every build (no minimum MCU SW is documented)\n",
);

#[test]
fn board_list_equals_the_recorded_one() {
    assert_eq!(CATALOGUE.reference().board_list(), BOARD_LIST);
}

/// The pinned view is the four reference boards, by id, in pinned order: the exactness tests hold it, so a phone added
/// to the catalogue grows the catalogue's own `--board list` (a deliberate change, compared base against head) and never
/// edits the proof that ngfxe reproduces the recorded outputs.
#[test]
fn the_reference_view_is_the_four_reference_boards() {
    let ids: Vec<&str> = CATALOGUE.reference().boards().map(|b| b.id).collect();
    assert_eq!(ids, CONFIG.iter().map(|(b, _, _)| *b).collect::<Vec<_>>());
    assert_eq!(ids, ngfxe_catalogue::REFERENCE_BOARDS);
    for b in CATALOGUE.reference().boards() {
        assert!(ngfxe_catalogue::is_reference(b.id), "{}", b.id);
    }
}
