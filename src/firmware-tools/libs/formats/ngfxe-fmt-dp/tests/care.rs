// SPDX-License-Identifier: MPL-2.0

//! The Care-era manifests (`dp.vpl`, `dp.signature`, `dp.dcp-config`, `dp.variant-config`) on synthetic documents from
//! the testkit's builder: each claimed by exactly its own format among the family's, opened, its identity as parsed;
//! the VPL's files with their CRC-32s, the signatures' encodings, the product configuration's platforms; and hostile
//! mutations of every document that never panic.

use ngfxe_bytes::Memory;
use ngfxe_fmt_dp::care::{ProductConfig, Signatures, VariantConfig, Vpl};
use ngfxe_fmt_dp::formats;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::format::Probe;
use ngfxe_testkit::fw;
use ngfxe_testkit::synth::care::{File, Identity, product_config, signatures, variant_config, vpl};
use proptest::prelude::*;

const ID: Identity<'static> = Identity {
    type_designator: "RM-000",
    product_code: "0000042",
    group: "EURO",
    sw: "06.21",
};

fn docs() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        (
            "dp.vpl",
            vpl(
                &ID,
                &[
                    File {
                        name: "rm000__06.21.mcusw",
                        file_type: "Binary",
                        subtype: "Mcu",
                        crc: Some(0x1234_ABCD),
                    },
                    File {
                        name: "RM000_0000042_06.21_001.dcp",
                        file_type: "Dcp",
                        subtype: "Dcp",
                        crc: Some(0x0BAD_CAFE),
                    },
                    File {
                        name: "RM000_0000042_06.21_001_signature.bin",
                        file_type: "Signature",
                        subtype: "Signature",
                        crc: None,
                    },
                ],
            ),
        ),
        (
            "dp.signature",
            signatures(&["RM000_0000042_06.21_001.vpl", "RM000_0000042_06.21_001.dcp"], 128),
        ),
        (
            "dp.dcp-config",
            product_config("RM-000", &[("Refurbish", "BB5"), ("BackupRestore", "BB5")]),
        ),
        ("dp.variant-config", variant_config(&ID, &["rm000__06.21.mcusw"])),
    ]
}

/// The family's formats that claim `b`.
fn claims(b: &[u8]) -> Vec<&'static str> {
    fw::claims(&formats(), &fw::head_only(b, None))
        .into_iter()
        .map(|f| f.as_str())
        .collect()
}

#[test]
fn each_manifest_is_its_own_format_and_states_its_identity() {
    let d = DefaultCtx::default();
    for (id, doc) in docs() {
        assert_eq!(claims(&doc), [id], "{id}");
        let f = formats().into_iter().find(|f| f.id().as_str() == id).unwrap();
        let p = Probe {
            head: &doc,
            ..fw::head_only(&doc, None)
        };
        let c = fw::probe(f.as_ref(), &p);
        let container = f.open(&Memory::source(doc.clone()), &c[0], &d.ctx()).unwrap();
        assert!(container.outcome().is_supported(), "{id}");
        let identity = match id {
            "dp.vpl" => Some(Vpl::parse(&doc).unwrap().identity),
            "dp.variant-config" => Some(VariantConfig::parse(&doc).unwrap().identity),
            "dp.dcp-config" => {
                assert_eq!(
                    ProductConfig::parse(&doc).unwrap().type_designator.as_deref(),
                    Some("RM-000")
                );
                None
            }
            _ => None,
        };
        if let Some(i) = identity {
            assert_eq!(i.type_designator.as_deref(), Some("RM-000"), "{id}");
            assert_eq!(i.product_code.as_deref(), Some("0000042"), "{id}");
            assert_eq!(i.sw_version.as_deref(), Some("06.21"), "{id}");
        }
    }
    let v = Vpl::parse(&docs()[0].1).unwrap();
    assert_eq!(
        (v.files.len(), v.files[1].name.as_str(), v.files[1].crc),
        (3, "RM000_0000042_06.21_001.dcp", Some(0x0BAD_CAFE))
    );
    assert_eq!(v.files[2].crc, None);
    assert_eq!(v.identity.variant_group.as_deref(), Some("EURO"));
    let s = Signatures::parse(&docs()[1].1).unwrap();
    assert!(s.entries.iter().all(|e| e.encoding == "hex" && e.len == Some(128)));
    assert_eq!(ProductConfig::parse(&docs()[2].1).unwrap().platforms(), ["BB5"]);
    assert_eq!(
        VariantConfig::parse(&docs()[3].1).unwrap().files,
        ["rm000__06.21.mcusw"]
    );
}

fn exercise(b: &[u8]) {
    let _ = (
        Vpl::parse(b),
        Signatures::parse(b),
        ProductConfig::parse(b),
        VariantConfig::parse(b),
    );
    let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
    let p = fw::head_only(b, None);
    for f in formats() {
        for cand in fw::probe(f.as_ref(), &p) {
            if let Ok(x) = f.open(&Memory::source(b.to_vec()), &cand, &d.ctx()) {
                let _ = (x.outcome(), x.checks().len());
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn mutated_manifests_never_panic(
        which in 0usize..4,
        flips in prop::collection::vec((any::<usize>(), prop::sample::select(vec![b'<', b'>', b'/', b'&', b';', b'"', 0u8, 0xFF, b'x'])), 0..10),
        cut in any::<usize>(),
    ) {
        let mut b = docs()[which].1.clone();
        for (at, c) in flips {
            let at = at % b.len();
            b[at] = c;
        }
        let keep = cut % (b.len() + 1);
        b.truncate(keep);
        exercise(&b);
    }
}
