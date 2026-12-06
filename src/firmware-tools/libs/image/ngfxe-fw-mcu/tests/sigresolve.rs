// SPDX-License-Identifier: MPL-2.0

//! The resolver's level-1 cases with their synthetic images and expected values (masked matching, stride alignment, a
//! mid-pattern anchor, the literal kind, the union rule, every loader refusal), run through both models: the
//! `ngfxe.signatures/1` texts, and their `ngfxe.emu.signatures/2` twins written as code ([`SetDef`], the digests of the
//! synthetic patterns). Level 2, the corpus sweep, is `corpus.rs`; the built-in sets are `sets.rs`.

use ngfxe_fw_mcu::sig::{
    Isa, Kind, MAX_LEN, Schema, SetDef, SigDef, SigError, SigSet, Status, VariantDef, automask, find_anchor, hex,
    masked_digest, prefilter_tag,
};

/// The good set of the level-1 cases.
const GOOD_SET: &str = "schema = \"ngfxe.signatures/1\"\n\
flash_base = 0x01000000\n\
[[sig]]\n\
name = \"twohalf\"\n\
kind = \"code\"\n\
  [[sig.variant]]\n\
  isa = \"thumb\"\n\
  donor = \"synthetic\"\n\
  donor_va = 0x01000000\n\
  addend = 0\n\
  pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0D\"\n\
  mask    = \"FF FF FF 00 FF FF F8 00 F8 00 FF FF\"\n\
[[sig]]\n\
name = \"lit\"\n\
kind = \"literal\"\n\
  [[sig.variant]]\n\
  isa = \"arm\"\n\
  donor = \"synthetic\"\n\
  donor_va = 0x01000000\n\
  addend = 0\n\
  lit_off = 0x08\n\
  pattern = \"E1 A0 02 A2 E1 A0 12 A3 00 00 00 00\"\n\
  mask    = \"FF FF FF FF FF FF FF FF 00 00 00 00\"\n";

fn unhex(s: &str) -> Vec<u8> {
    s.split_whitespace()
        .map(|h| u8::from_str_radix(h, 16).unwrap())
        .collect()
}

/// The twin of a `/1` set written as code: every variant's pattern replaced by its digest (a `/1` set's digest is the
/// SHA-256 of its pattern, the masked window) and its tag, under the `/2` model's floors.
fn code_twin(set: &SigSet) -> Result<SigSet, SigError> {
    let variants: Vec<Vec<VariantDef<'_>>> = set
        .sigs
        .iter()
        .map(|s| {
            s.variants
                .iter()
                .map(|v| VariantDef {
                    isa: v.isa,
                    mask: &v.mask,
                    sha256: v.digest,
                    tag: v.tag,
                    addend: v.addend,
                    lit_off: (s.kind == Kind::Literal).then_some(v.lit_off),
                    donor: v.donor.image.as_deref().unwrap_or("synthetic"),
                    donor_va: v.donor.va,
                })
                .collect()
        })
        .collect();
    let sigs: Vec<SigDef<'_>> = set
        .sigs
        .iter()
        .zip(&variants)
        .map(|(s, v)| SigDef {
            name: &s.name,
            kind: s.kind,
            variants: v,
        })
        .collect();
    SigSet::from_def(&SetDef {
        flash_base: set.flash_base,
        sigs: &sigs,
    })
}

/// The set of a `/1` text and, when it meets the `/2` model's floors (64 significant bits and a three-byte anchor,
/// which the twelve-byte synthetic patterns mostly meet), its twin written as code: one resolver, fed by both models.
fn both(v1: &str) -> Vec<SigSet> {
    let a = SigSet::parse(v1).unwrap();
    let twin = code_twin(&a);
    let mut out = vec![a];
    if let Ok(b) = twin {
        assert_eq!(b.schema, Schema::V2);
        out.push(b);
    }
    out
}

const BODY: [u8; 12] = [0xB5, 0x70, 0x1C, 0x99, 0x1C, 0x11, 0xF7, 0xFF, 0xFE, 0x21, 0x20, 0x0D];

#[test]
fn loads_the_good_set() {
    let set = SigSet::parse(GOOD_SET).unwrap();
    assert_eq!(set.schema, Schema::V1);
    assert_eq!(set.sigs.len(), 2);
    assert_eq!(set.flash_base, 0x0100_0000);
    assert_eq!(set.sigs[0].variants.len(), 1);
    assert_eq!(set.sigs[0].variants[0].isa.stride(), 2);
    assert_eq!(set.sigs[1].variants[0].isa.stride(), 4);
    assert_eq!(set.index("twohalf"), Some(0));
    assert_eq!(set.index("nope"), None);
    // the anchor is the LONGEST run of concrete bytes: "B5 70 1C" at 0
    assert_eq!(set.sigs[0].variants[0].anchor, (0, 3));
}

#[test]
fn a_mid_pattern_anchor_is_only_a_hint() {
    let mid = "schema = \"ngfxe.signatures/1\"\nflash_base = 0x01000000\n\
        [[sig]]\nname = \"mid\"\nkind = \"code\"\n\
          [[sig.variant]]\n  isa = \"thumb\"\n  donor = \"s\"\n  donor_va = 0\n  addend = 0\n\
          pattern = \"A0 00 46 71 39 05 1C 0C 1D 05 F0 00 F8 00\"\n\
          mask    = \"FF 00 FF FF FF FF FF FF FF FF F8 00 F8 00\"\n";
    let body = [
        0xA0u8, 0x06, 0x46, 0x71, 0x39, 0x05, 0x1C, 0x0C, 0x1D, 0x05, 0xF7, 0xA1, 0xFA, 0xF7,
    ];
    for s3 in both(mid) {
        assert_eq!(s3.sigs[0].variants[0].anchor, (2, 8));
        let mut buf = [0xAAu8; 64];
        buf[0x12..0x12 + body.len()].copy_from_slice(&body);
        let r = s3.resolve_one(0, &buf);
        assert_eq!(r.status, Status::Resolved);
        assert_eq!(r.value, 0x0100_0012);
        // a hit that would start BEFORE the buffer must not be invented
        let mut buf = [0xAAu8; 64];
        buf[..body.len() - 2].copy_from_slice(&body[2..]);
        assert_eq!(s3.resolve_one(0, &buf).status, Status::Miss);
    }
}

#[test]
fn one_match_of_each_and_the_sigdump_line() {
    for set in both(GOOD_SET) {
        let mut img = [0xAAu8; 128];
        // twohalf at 0x10: the wildcard byte and the BL offsets differ from the donor, and it must still match
        img[0x10..0x1C].copy_from_slice(&BODY);
        // lit at 0x40, with 0x11223344 eight bytes in
        img[0x40..0x4C].copy_from_slice(&[0xE1, 0xA0, 0x02, 0xA2, 0xE1, 0xA0, 0x12, 0xA3, 0x11, 0x22, 0x33, 0x44]);
        let res = set.resolve_all(&img);
        assert_eq!(res.iter().filter(|r| r.status == Status::Resolved).count(), 2);
        assert_eq!(res[0].value, 0x0100_0010);
        assert_eq!(res[0].hits, 1);
        assert_eq!(res[1].value, 0x1122_3344, "big-endian");
        assert_eq!(
            set.sigdump(&res, Some("synthetic")),
            "[sigdump] synthetic twohalf=0x01000010 lit=0x11223344"
        );
    }
}

#[test]
fn stride_miss_and_ambiguity() {
    for set in both(GOOD_SET) {
        // the same bytes at an ODD offset must NOT match
        let mut img = [0xAAu8; 128];
        img[0x11..0x1D].copy_from_slice(&BODY);
        assert_eq!(set.resolve_one(0, &img).status, Status::Miss);

        // MISS is reported, not guessed
        let img = [0u8; 128];
        assert_eq!(set.resolve_one(0, &img).status, Status::Miss);
        let res = set.resolve_all(&img);
        assert_eq!(set.sigdump(&res, None), "[sigdump] twohalf=MISS lit=MISS");
        assert_eq!(set.value(&res, "twohalf"), None);

        // two hits at two addresses is AMBIGUOUS, never a tiebreak
        let mut img = [0xAAu8; 128];
        img[0x10..0x1C].copy_from_slice(&BODY);
        img[0x30..0x3C].copy_from_slice(&BODY);
        let r = set.resolve_one(0, &img);
        assert_eq!(r.status, Status::Ambiguous);
        assert_eq!((r.nvalues, r.hits), (2, 2));
        let res = set.resolve_all(&img);
        assert!(set.sigdump(&res, Some("amb")).contains("twohalf=AMBIG(2)"));
    }
}

#[test]
fn two_variants_agreeing_on_one_address_resolve() {
    let two_same = "schema = \"ngfxe.signatures/1\"\nflash_base = 0x01000000\n\
        [[sig]]\nname = \"dup\"\nkind = \"code\"\n\
          [[sig.variant]]\n  isa = \"thumb\"\n  donor = \"s\"\n  donor_va = 0\n  addend = 0\n\
          pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0D\"\n\
          mask    = \"FF FF FF 00 FF FF F8 00 F8 00 FF FF\"\n\
          [[sig.variant]]\n  isa = \"thumb\"\n  donor = \"s\"\n  donor_va = 0\n  addend = 0\n\
          pattern = \"B5 70 1C 00 1C 11 00 00 00 00 20 0D\"\n\
          mask    = \"FF FF FF 00 FF FF 00 00 00 00 FF FF\"\n";
    for s2 in both(two_same) {
        let mut img = [0xAAu8; 128];
        img[0x10..0x1C].copy_from_slice(&BODY);
        let r = s2.resolve_one(0, &img);
        assert_eq!(r.status, Status::Resolved);
        assert_eq!((r.hits, r.nvalues, r.value), (2, 1, 0x0100_0010));
        assert_eq!(r.variant, 0, "the first variant produced the value");
    }
}

#[test]
fn more_than_eight_values_overflow_into_ambiguous() {
    let set = SigSet::parse(GOOD_SET).unwrap();
    let mut img = vec![0xAAu8; 16 * 12 + 16];
    for k in 0..10 {
        img[k * 16..k * 16 + 12].copy_from_slice(&BODY);
    }
    let r = set.resolve_one(0, &img);
    assert_eq!(r.status, Status::Ambiguous);
    assert_eq!(r.nvalues, 8, "the accumulator caps at eight");
    assert_eq!(r.hits, 10, "every hit is counted");
}

#[test]
fn a_literal_past_the_end_is_a_hit_without_a_value() {
    let set = SigSet::parse(GOOD_SET).unwrap();
    // the literal's word lies at +8..+12: put the body where +8 is still inside but +12 is not
    let mut img = vec![0xAAu8; 0x20];
    img[0x14..0x20].copy_from_slice(&[0xE1, 0xA0, 0x02, 0xA2, 0xE1, 0xA0, 0x12, 0xA3, 0x11, 0x22, 0x33, 0x44]);
    let r = set.resolve_one(1, &img);
    assert_eq!((r.status, r.value), (Status::Resolved, 0x1122_3344));
    let lit_far = GOOD_SET.replace("lit_off = 0x08", "lit_off = 0x0A");
    let set = SigSet::parse(&lit_far).unwrap();
    let r = set.resolve_one(1, &img);
    assert_eq!((r.status, r.hits, r.nvalues), (Status::Miss, 1, 0));
}

/// A `/1` text that differs from a known-good body by one line must not load.
fn fails(toml: &str, why: &str) {
    match SigSet::parse(toml) {
        Ok(_) => panic!("expected a load failure: {why}"),
        Err(e) => assert!(!e.to_string().is_empty(), "failed without a message: {why}"),
    }
}

#[test]
fn loader_error_paths_one_per_rule() {
    fails(
        "schema = \"ngfxe.signatures/1\"\nflash_base = 0\nwat = 1\n",
        "unknown root key",
    );
    assert!(matches!(
        SigSet::parse("schema = \"ngfxe.signatures/2\"\nflash_base = 0\n[[sig]]\nname=\"a\"\nkind=\"code\"\n"),
        Err(SigError::Schema(_))
    ));
    fails(
        "schema = \"ngfxe.signatures/1\"\nflash_base = 0\n[[sig]]\nname=\"a\"\nkind=\"code\"\n",
        "no [[sig.variant]]",
    );
    let head = "schema = \"ngfxe.signatures/1\"\nflash_base = 0\n[[sig]]\nname=\"a\"\nkind=\"code\"\n\
        [[sig.variant]]\n  isa = \"thumb\"\n  donor = \"s\"\n  donor_va = 0\n  addend = 0\n";
    let bad = [
        (
            "  pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0D\"\n  mask    = \"FF FF FF 00 FF FF F8 00 F8 00 FF\"\n",
            "pattern/mask length mismatch",
        ),
        (
            "  pattern = \"B5 70 1C 0C 1C 11 F0 00 F8 00 20 0D\"\n  mask    = \"FF FF FF 00 FF FF F8 00 F8 00 FF FF\"\n",
            "pattern byte its mask ignores",
        ),
        (
            "  pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0D\"\n  mask    = \"00 00 00 00 00 00 00 00 00 00 00 00\"\n",
            "all-wildcard signature",
        ),
        (
            "  pattern = \"B5 70 1C 00\"\n  mask = \"FF FF FF 00\"\n",
            "shorter than MIN_LEN",
        ),
        (
            "  pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0\"\n  mask    = \"FF FF FF 00 FF FF F8 00 F8 00 FF FF\"\n",
            "odd hex digit",
        ),
        (
            "  pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0D\"\n  mask    = \"FF FF FF 00 FF FF F8 00 F8 00 FF FF\"\n  extra = 1\n",
            "unknown variant key",
        ),
        (
            "  lit_off = 4\n  pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0D\"\n  mask    = \"FF FF FF 00 FF FF F8 00 F8 00 FF FF\"\n",
            "lit_off on a code signature",
        ),
    ];
    for (tail, why) in bad {
        fails(&format!("{head}{tail}"), why);
    }
    fails(
        "schema = \"ngfxe.signatures/1\"\nflash_base = 0\n[[sig]]\nname=\"a\"\nkind=\"code\"\n\
          [[sig.variant]]\n  isa = \"jazelle\"\n  donor = \"s\"\n  donor_va = 0\n  addend = 0\n\
          pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0D\"\n  mask    = \"FF FF FF 00 FF FF F8 00 F8 00 FF FF\"\n",
        "unknown isa",
    );
    fails(
        "schema = \"ngfxe.signatures/1\"\nflash_base = 0\n[[sig]]\nname=\"a\"\nkind=\"code\"\n\
          [[sig.variant]]\n  isa = \"arm\"\n  donor = \"s\"\n  donor_va = 0\n  addend = 0\n\
          pattern = \"E1 A0 02 A2 E1 A0 12 A3 E1 80 0D 83 11 22\"\n\
          mask    = \"FF FF FF FF FF FF FF FF FF FF FF FF FF FF\"\n",
        "ARM signature not a whole number of words",
    );
    fails(
        &format!(
            "{GOOD_SET}[[sig]]\nname = \"twohalf\"\nkind = \"code\"\n\
              [[sig.variant]]\n  isa = \"thumb\"\n  donor = \"s\"\n  donor_va = 0\n  addend = 0\n\
              pattern = \"B5 70 1C 00 1C 11 F0 00 F8 00 20 0D\"\n  mask    = \"FF FF FF 00 FF FF F8 00 F8 00 FF FF\"\n"
        ),
        "duplicate signature name",
    );
}

/// A synthetic variant written as code, with enough bits to be committable: 16 bytes, 106 significant bits; the digest
/// and tag of `pattern`, or `sha256` when given.
fn code_set(sha256: Option<[u8; 32]>) -> SigSet {
    const MASK: [u8; 16] = hex::<16>("FF FF FF FF FF FF F8 00 F8 00 FF FF FF FF FF FF");
    let pat = unhex("B5 70 1C 04 1C 11 F0 00 F8 00 20 0D 47 70 46 C0");
    let (a, _) = find_anchor(&MASK);
    let variants = [VariantDef {
        isa: Isa::Thumb,
        mask: &MASK,
        sha256: sha256.unwrap_or_else(|| masked_digest(&pat, &MASK)),
        tag: prefilter_tag(&pat[a..a + 3]),
        addend: 0,
        lit_off: None,
        donor: "synthetic",
        donor_va: 0x0100_0000,
    }];
    SigSet::from_def(&SetDef {
        flash_base: 0x0100_0000,
        sigs: &[SigDef {
            name: "s",
            kind: Kind::Code,
            variants: &variants,
        }],
    })
    .unwrap()
}

#[test]
fn a_set_written_as_code_resolves_through_its_digest() {
    let set = code_set(None);
    assert_eq!(set.schema, Schema::V2);
    assert_eq!(set.sigs[0].variants[0].significant_bits(), 106);
    let mut img = vec![0x55u8; 64];
    img[0x20..0x30].copy_from_slice(&unhex("B5 70 1C 04 1C 11 F7 FF FE 21 20 0D 47 70 46 C0"));
    assert_eq!(set.sigdump(&set.resolve_all(&img), None), "[sigdump] s=0x01000020");
    // the digest decides: a flipped digest matches nothing
    let mut flipped = set.sigs[0].variants[0].digest;
    flipped[0] ^= 1;
    let set = code_set(Some(flipped));
    assert_eq!(set.resolve_all(&img)[0].status, Status::Miss);
}

#[test]
fn an_ngfxe_signatures_2_file_is_not_read() {
    // the model's sets are Rust code now; its TOML spelling is refused by name, never half-read
    let text = "schema = \"ngfxe.emu.signatures/2\"\nflash_base = 0x01000000\n";
    match SigSet::parse(text) {
        Err(SigError::Rule { what, .. }) => assert!(what.contains("Rust code"), "{what}"),
        other => panic!("a /2 file loaded or failed otherwise: {other:?}"),
    }
}

#[test]
fn automask_matches_sig_gen() {
    // the automask's recorded self-test cases
    let m = automask(&unhex("1C 0C F0 20 FD 22 48 69 A0 13 B5 70"), Isa::Thumb);
    assert_eq!(m, unhex("FF FF F8 00 F8 00 FF 00 FF 00 FF FF"));
    assert_eq!(
        automask(&unhex("F0 20 1C 0C"), Isa::Thumb),
        unhex("FF FF FF FF"),
        "a lone F0xx is no BL"
    );
    assert_eq!(
        automask(&unhex("EB 00 FF FE EE 07 0F 1A E1 2F FF 1E"), Isa::Arm),
        unhex("FF 00 00 00 FF FF FF FF FF FF FF FF")
    );
    assert_eq!(
        automask(&unhex("E5 9F 12 34"), Isa::Arm),
        unhex("FF FF F0 00"),
        "ARM LDR-literal"
    );
    assert_eq!(find_anchor(&unhex("FF 00 FF FF FF 00")), (2, 3));
    const { assert!(MAX_LEN >= 44, "the longest shipped window fits") };
}
