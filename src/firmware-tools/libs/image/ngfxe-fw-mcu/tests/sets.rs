// SPDX-License-Identifier: MPL-2.0

//! The built-in landmark sets as code: each loads under the `ngfxe.emu.signatures/2` model's rules, names the landmarks
//! its consumers ask for, holds masks, digests and tags only, and agrees with its recipe in everything that does not
//! need the donor's bytes (the structural half of `cargo xtask gen signatures --check`, which runs without the corpus).
//! And the recipe's derivation ([`recipe::derive`]) on synthetic donors: the mask, the floors, the refusals.

use ngfxe_fw_mcu::sig::{
    BUILTIN, DCT4, DCT4_UEM, Isa, Kind, MIN_SIGNIFICANT_BITS, PREFILTER_WIDTH, Schema, SetDef, SigDef, SigSet,
    VariantDef, find_anchor, hex,
};

#[path = "support/recipe.rs"]
mod recipe;
#[path = "support/recipes.rs"]
mod recipes;

use recipe::{Cut, RecipeSig, SigRecipe};

#[test]
fn every_builtin_set_loads() {
    assert_eq!(BUILTIN.len(), recipes::ALL.len(), "a set per recipe");
    for (name, def) in BUILTIN {
        let set = SigSet::from_def(def).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(set.schema, Schema::V2);
        for s in &set.sigs {
            for v in &s.variants {
                assert!(v.significant_bits() >= MIN_SIGNIFICANT_BITS, "{name}: {}", s.name);
                assert!(v.anchor.1 >= PREFILTER_WIDTH, "{name}: {}", s.name);
            }
        }
    }
}

#[test]
fn the_dct4_set_names_the_acceptance_landmarks() {
    let set = SigSet::from_def(&DCT4).unwrap();
    let names: Vec<&str> = set.sigs.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "assert_fail",
            "hw_reset_generate",
            "hw_cbus_ready",
            "delay",
            "delay_k",
            "cp15_veneer"
        ]
    );
    let n: Vec<usize> = set.sigs.iter().map(|s| s.variants.len()).collect();
    assert_eq!(n, vec![7, 1, 2, 2, 2, 1], "the recipe's 15 variants");
    assert_eq!(set.flash_base, 0x0100_0000);
    assert!(
        set.sigs
            .iter()
            .all(|s| s.variants.iter().all(|v| v.donor.image.is_some()))
    );
}

/// Every committed variant against its recipe: the names, kinds and order; per variant the isa, the length, the
/// addend, the literal offset, the donor and its address; every `wild` byte `00` and every `keep` byte `FF` in the
/// mask; and every other mask byte one `automask` can give (`FF`, `F8`, `F0`, `00`).
#[test]
fn every_builtin_set_is_its_recipe() {
    for ((name, def), r) in BUILTIN.iter().zip(recipes::ALL) {
        assert_eq!(*name, r.name);
        assert_eq!(def.flash_base, r.flash_base, "{name}");
        assert_eq!(def.sigs.len(), r.sigs.len(), "{name}: landmarks");
        for (s, rs) in def.sigs.iter().zip(r.sigs) {
            let at = format!("{name}: {}", s.name);
            assert_eq!((s.name, s.kind), (rs.name, rs.kind), "{at}");
            assert_eq!(s.variants.len(), rs.variants.len(), "{at}: variants");
            for (i, (v, c)) in s.variants.iter().zip(rs.variants).enumerate() {
                let at = format!("{at}#{i}");
                assert_eq!(v.isa, c.isa, "{at}: isa");
                assert_eq!(v.mask.len(), c.len, "{at}: length");
                assert_eq!((v.addend, v.lit_off), (c.addend, c.lit_off), "{at}: addend, lit_off");
                assert_eq!((v.donor, v.donor_va), (c.donor, c.donor_va), "{at}: donor");
                for &k in c.wild {
                    assert_eq!(v.mask[k], 0x00, "{at}: wild byte {k}");
                }
                for &k in c.keep {
                    assert_eq!(v.mask[k], 0xFF, "{at}: kept byte {k}");
                }
                assert!(
                    v.mask.iter().all(|m| matches!(m, 0xFF | 0xF8 | 0xF0 | 0x00)),
                    "{at}: a mask byte automask cannot give"
                );
            }
        }
    }
}

#[test]
fn the_uem_set_resolves_to_its_loads() {
    let set = SigSet::from_def(&DCT4_UEM).unwrap();
    for s in &set.sigs {
        assert_eq!(s.kind, Kind::Code, "{}", s.name);
        for v in &s.variants {
            // the load sits at the addend: its opcode and register kept, its immediate wild
            let at = usize::try_from(v.addend).unwrap();
            assert_eq!((v.mask[at] & 0xF8, v.mask[at + 1]), (0xF8, 0x00), "{}", s.name);
        }
    }
}

// ---- the model's rules on a definition ------------------------------------------------------------------------------

const MASK: [u8; 16] = hex::<16>("FF FF FF FF FF FF F8 00 F8 00 FF FF FF FF FF FF");

fn variant(mask: &[u8], lit_off: Option<u8>) -> VariantDef<'_> {
    VariantDef {
        isa: Isa::Thumb,
        mask,
        sha256: [0; 32],
        tag: 0,
        addend: 0,
        lit_off,
        donor: "synthetic",
        donor_va: 0x0100_0000,
    }
}

fn load(kind: Kind, v: VariantDef<'_>) -> Result<SigSet, String> {
    let variants = [v];
    let sigs = [SigDef {
        name: "s",
        kind,
        variants: &variants,
    }];
    SigSet::from_def(&SetDef {
        flash_base: 0x0100_0000,
        sigs: &sigs,
    })
    .map_err(|e| e.to_string())
}

fn fails(kind: Kind, v: VariantDef<'_>, why: &str) {
    let e = load(kind, v).expect_err(why);
    assert!(!e.is_empty(), "{why}");
}

#[test]
fn a_definition_breaking_a_rule_does_not_load() {
    assert!(load(Kind::Code, variant(&MASK, None)).is_ok());
    assert!(load(Kind::Literal, variant(&MASK, Some(4))).is_ok());
    assert!(
        load(Kind::Code, variant(&MASK[..14], None)).is_ok(),
        "14 bytes are whole Thumb instructions"
    );
    fails(Kind::Code, variant(&MASK, Some(4)), "lit_off on a code landmark");
    fails(Kind::Literal, variant(&MASK, None), "a literal without lit_off");
    fails(Kind::Code, variant(&MASK[..10], None), "under 12 bytes");
    let short = hex::<16>("FF FF 00 FF FF 00 FF FF 00 FF FF 00 FF FF 00 FF");
    fails(Kind::Code, variant(&short, None), "a two-byte anchor");
    let few = hex::<16>("FF FF FF 00 00 00 00 00 00 00 00 00 FF FF FF FF");
    fails(Kind::Code, variant(&few, None), "56 significant bits");
    let long = [0xFFu8; 98];
    fails(Kind::Code, variant(&long, None), "over 96 bytes");
    let arm = VariantDef {
        isa: Isa::Arm,
        ..variant(&MASK[..14], None)
    };
    fails(Kind::Code, arm, "an ARM window of 14 bytes");
    // no landmark, and a name twice
    assert!(
        SigSet::from_def(&SetDef {
            flash_base: 0,
            sigs: &[]
        })
        .is_err()
    );
    let variants = [variant(&MASK, None)];
    let twice = [
        SigDef {
            name: "a",
            kind: Kind::Code,
            variants: &variants,
        },
        SigDef {
            name: "a",
            kind: Kind::Code,
            variants: &variants,
        },
    ];
    assert!(
        SigSet::from_def(&SetDef {
            flash_base: 0,
            sigs: &twice
        })
        .is_err()
    );
}

#[test]
fn hex_reads_masks_and_digests() {
    assert_eq!(hex::<4>("B5 70 1C 00"), [0xB5, 0x70, 0x1C, 0x00]);
    assert_eq!(hex::<2>("af94"), [0xAF, 0x94]);
    assert_eq!(find_anchor(&MASK), (0, 6), "the first of two equal runs");
}

// ---- the derivation -------------------------------------------------------------------------------------------------

const PROBE: SigRecipe<'static> = SigRecipe {
    name: "probe",
    what: "a synthetic set",
    flash_base: 0x0100_0000,
    sigs: &[RecipeSig {
        name: "probe",
        kind: Kind::Code,
        what: "a synthetic landmark",
        variants: &[Cut {
            isa: Isa::Thumb,
            donor: "synthetic.bin",
            donor_va: 0x0100_0010,
            len: 16,
            wild: &[3],
            keep: &[],
            addend: 2,
            lit_off: None,
            why: "made up",
        }],
    }],
};

fn donor() -> Vec<u8> {
    let mut img = vec![0u8; 0x40];
    // push {r4-r6,lr}; mov r4,r0; BL pair; ldr r0,[pc,#4]; movs r0,#13; bx lr; nop
    img[0x10..0x20].copy_from_slice(&[
        0xB5, 0x70, 0x1C, 0x04, 0xF0, 0x12, 0xF8, 0x34, 0x48, 0x01, 0x20, 0x0D, 0x47, 0x70, 0x46, 0xC0,
    ]);
    img
}

#[test]
fn derive_masks_hashes_and_finds_the_shape_wherever_it_moves() {
    let img = donor();
    let set = recipe::derive(&PROBE, |p| (p == "synthetic.bin").then_some(img.as_slice())).unwrap();
    let v = &set.sigs[0].variants[0];
    assert_eq!(v.mask, hex::<16>("FF FF FF 00 F8 00 F8 00 FF 00 FF FF FF FF FF FF"));
    assert_eq!(v.digest, ngfxe_fw_mcu::sig::masked_digest(&img[0x10..0x20], &v.mask));
    let res = set.resolve_all(&img);
    assert_eq!(set.sigdump(&res, None), "[sigdump] probe=0x01000012");
    // the derived set finds the shape wherever it moves, whatever the wildcards hold
    let mut moved = vec![0x55u8; 0x80];
    moved[0x40..0x50].copy_from_slice(&img[0x10..0x20]);
    moved[0x43] = 0x99;
    moved[0x45] = 0x77;
    let res = set.resolve_all(&moved);
    assert_eq!(set.sigdump(&res, Some("moved")), "[sigdump] moved probe=0x01000042");
    assert_eq!(PROBE.donors(), ["synthetic.bin"]);
}

#[test]
fn derive_refuses_what_the_model_forbids() {
    let img = donor();
    let with = |c: Cut<'static>| {
        let variants = [c];
        let sigs = [RecipeSig {
            variants: &variants,
            ..PROBE.sigs[0]
        }];
        let r = SigRecipe { sigs: &sigs, ..PROBE };
        recipe::derive(&r, |_| Some(img.as_slice())).map(|_| ())
    };
    let c = PROBE.sigs[0].variants[0];
    assert!(with(c).is_ok());
    assert!(with(Cut { len: 10, ..c }).is_err(), "under 12 bytes");
    assert!(
        with(Cut {
            wild: &[0, 1, 2, 3, 8, 10, 11, 12, 13],
            ..c
        })
        .is_err(),
        "too few significant bits or a short anchor"
    );
    assert!(
        with(Cut {
            donor_va: 0x0100_0038,
            ..c
        })
        .is_err(),
        "a window past the donor"
    );
    assert!(with(Cut { wild: &[16], ..c }).is_err(), "a wild index past the window");
    assert!(
        with(Cut { lit_off: Some(4), ..c }).is_err(),
        "lit_off on a code landmark"
    );
    assert!(recipe::derive(&PROBE, |_| None).is_err(), "no donor");
}

// ---- a set's identity -----------------------------------------------------------------------------------------------

/// The built-in sets' identities (`SetDef::identity`), which a session's replay log records for the set it resolved:
/// a regenerated set moves them, and a replay of a log recorded with the old set then refuses (its `Signatures` blob
/// differs) instead of running with other landmarks. Pin the new values in the commit that changes a set.
const PINNED_IDENTITY: [(&str, &str); 4] = [
    (
        "dct4",
        "b542ada31d1640b1d9726e85edb7d67ab3be10932fdd8eaa2cce93711940eb64",
    ),
    (
        "dct4_uem",
        "1ba79fbf3056caf4c9ac48ed2e6d4f4a36cf9824c446e41907245892e84030c3",
    ),
    (
        "dct4_0622",
        "b703d5a4ddf2c60feb79cf9b52472385483daed1d542aa3272d957d53d1007d8",
    ),
    (
        "dct4_0620",
        "3bda73e977c9271a6e6dba4139811f919164f680bc9fcd795bebda9effea32a8",
    ),
];

/// A one-landmark set of `v`, for the identity's sensitivity.
fn one(v: VariantDef<'_>, flash_base: u32) -> [u8; 32] {
    let variants = [v];
    let sigs = [SigDef {
        name: "assert_fail",
        kind: Kind::Code,
        variants: &variants,
    }];
    SetDef {
        flash_base,
        sigs: &sigs,
    }
    .identity()
}

#[test]
fn a_set_s_identity_is_what_resolution_reads() {
    for ((name, def), (pinned_name, pinned)) in BUILTIN.iter().zip(PINNED_IDENTITY) {
        assert_eq!(*name, pinned_name);
        assert_eq!(
            ngfxe_digest::Hex(&def.identity()).to_string(),
            pinned,
            "{name}: the built-in set's identity moved -- replay logs recorded with the old set will refuse to replay; \
             if the set changed on purpose, pin the new value"
        );
    }
    assert_ne!(DCT4.identity(), DCT4_UEM.identity());
    let v = DCT4.sigs[0].variants[0];
    let base = one(v, DCT4.flash_base);
    // provenance is not identity
    assert_eq!(
        one(
            VariantDef {
                donor: "elsewhere.bin",
                donor_va: 0,
                ..v
            },
            DCT4.flash_base
        ),
        base
    );
    // everything resolution reads is
    let mut mask = v.mask.to_vec();
    mask[0] ^= 0x08;
    let mut sha = v.sha256;
    sha[31] ^= 1;
    for changed in [
        VariantDef { mask: &mask, ..v },
        VariantDef { sha256: sha, ..v },
        VariantDef { tag: v.tag ^ 1, ..v },
        VariantDef { addend: 2, ..v },
        VariantDef { lit_off: Some(0), ..v },
        VariantDef { isa: Isa::Arm, ..v },
    ] {
        assert_ne!(one(changed, DCT4.flash_base), base, "{changed:?}");
    }
    assert_ne!(one(v, 0), base, "the flash base");
}
