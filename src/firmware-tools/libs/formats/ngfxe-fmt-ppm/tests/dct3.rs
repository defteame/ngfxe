// SPDX-License-Identifier: MPL-2.0

//! DCT-3 language packs on synthetic windows from the testkit: the v0 big-endian grammar with a DCT-3 banner
//! (`V 05.84`/`V  5.31`, `DD-MM-YY`, the designator, `(c) NMP.`, padded with NUL and `0xFF`) and a letter, read by
//! `ppm.window` with the header's fields. Measured on the DCT-3 collection: every language pack's window (a FIASCO
//! file's `@window` view) parses this way, every chunk sum good.

use ngfxe_bytes::Memory;
use ngfxe_fmt_ppm::format::{PPM_WINDOW, PpmFormat};
use ngfxe_fmt_ppm::model::Ppm;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::format::Format;
use ngfxe_fw_core::{Endian, Outcome};
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::ppm::{ChunkSpec, SubSpec, WindowSpec, window};

fn dct3_pack(banner: &[u8], letter: [u8; 4]) -> Vec<u8> {
    let text = ChunkSpec::new(
        b"TEXT",
        b"V0584",
        vec![
            SubSpec {
                id: 1,
                name: *b"ENGL",
                flags: [0x98, 0, 0, 0],
                body: b"synthetic".to_vec(),
            },
            SubSpec {
                id: 2,
                name: *b"FINN",
                flags: [0x98, 0, 0, 0],
                body: b"x".to_vec(),
            },
        ],
    );
    let mut b = banner.to_vec();
    b.resize(36, 0xFF);
    window(&WindowSpec {
        banner: b,
        letter,
        ..WindowSpec::ppm(vec![text])
    })
}

#[test]
fn a_dct3_language_pack_reads_as_a_v0_window() {
    for (banner, field, date) in [
        (&b"V 05.84\n13-07-01\nNSE-91\n(c) NMP.\0"[..], "V 05.84", "13-07-01"),
        (b"V  5.31\n08-03-02\nNSE-91\n(c) NMP.\0", "V  5.31", "08-03-02"),
    ] {
        let w = dct3_pack(banner, *b"B\0\xFF\xFF");
        let p = Ppm::parse(&w).unwrap();
        assert_eq!((p.header.order, p.header.version()), (Endian::Big, 0));
        assert!(p.complete());
        assert_eq!(p.header.banner_fields()[..4], [field, date, "NSE-91", "(c) NMP."]);
        assert_eq!(p.header.letter_text(), "B");
        assert_eq!(p.languages(), ["ENGL", "FINN"]);

        let f = PpmFormat(Endian::Big);
        let cands = fw::probe(&f, &fw::head_only(&w, None));
        assert_eq!(cands[0].format, PPM_WINDOW);
        let c = f
            .open(&Memory::source(w.clone()), &cands[0], &DefaultCtx::default().ctx())
            .unwrap();
        assert_eq!(c.outcome(), Outcome::Supported);
    }
}
