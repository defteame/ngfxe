// SPDX-License-Identifier: MPL-2.0

//! The DCT-3 corpus's configuration formats on synthetic text (nothing here is cut from a package): the DCT-3 market
//! INI and its pairing of the MCU file with the language packs, the DCT-3 profile word, the prommer's flash-update INI,
//! the `.pp`/`.ppu` profiles decoded together, and the CDMA NFP manifests (whose `Password=` is never kept); every one
//! through the family's probes, so that no two formats claim the same file. Hostile text never panics.

use ngfxe_bytes::Memory;
use ngfxe_fmt_dp::dct3::{
    DCT3_MARKET_INI, FLASHUPDATE_INI, FlashUpdateIni, MarketIni, MarketIniFormat, PP_DCT3, ProfileWordFormat,
    profile_word,
};
use ngfxe_fmt_dp::ini::Ini;
use ngfxe_fmt_dp::nfp::{NFP_HEADER, NFP_INDEX, NfpHeader, NfpHeaderFormat, NfpIndexFormat, index};
use ngfxe_fmt_dp::profile::{FeatureKind, PP, PPU, decode, dictionary, profile};
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::format::{Candidate, Container, Format};
use ngfxe_fw_core::{FormatId, Outcome};
use ngfxe_testkit::fw;
use proptest::prelude::*;

fn probe(f: &dyn Format, b: &[u8], name: Option<&str>) -> Vec<Candidate> {
    fw::probe(f, &fw::head_only(b, name))
}

/// Every format of the family that claims `b` (named `name`).
fn claims(b: &[u8], name: Option<&str>) -> Vec<FormatId> {
    fw::claims(&ngfxe_fmt_dp::formats(), &fw::head_only(b, name))
}

fn open(f: &dyn Format, b: &[u8], name: Option<&str>) -> Box<dyn Container> {
    let c = probe(f, b, name).into_iter().next().expect("a candidate");
    f.open(&Memory::source(b.to_vec()), &c, &DefaultCtx::default().ctx())
        .unwrap()
}

const MARKET_INI: &[u8] = b";Synthetic market file\r\n[NSE-91_RESTOREFILES]\r\nEraseDefinedArea=Yes\r\n\
LowEraseLimit=200000\r\nHighEraseLimit=3FFFFF\r\nImageFile=nse919.230\r\nROM4ImageFile=\r\nMarket1=EUROPE\r\n\
MarketDesc1=Europe (0000001)\r\nMarket2=ASIA\r\nMarketDesc2=Asia (0000002)\r\nMarket3=EUROPE2\r\nLastSelection=1\r\n\
\r\n[EUROPE]\r\nPpmFile=nse919.23a\r\nPpFile=europe.pp\r\nWugFile=\r\nCliFile=\r\n[ASIA]\r\nPpmFile=nse919.23b\r\n\
PpFile=asia.pp\r\n[EUROPE2]\r\nPpmFile=NSE919.23A\r\n";

#[test]
fn a_market_ini_pairs_the_mcu_file_with_its_language_packs() {
    assert_eq!(claims(MARKET_INI, Some("nse-91.ini")), vec![DCT3_MARKET_INI]);
    let m = MarketIni::from_ini(&Ini::parse(MARKET_INI)).unwrap();
    assert_eq!(m.product, "NSE-91");
    assert_eq!(m.erase_defined_area, Some(true));
    assert_eq!(m.erase, Some((0x20_0000, 0x3F_FFFF)));
    assert_eq!(m.image_file.as_deref(), Some("nse919.230"));
    assert_eq!(m.rom4_image_file, None);
    let ids: Vec<&str> = m.markets.iter().map(|x| x.id.as_str()).collect();
    assert_eq!(ids, ["EUROPE", "ASIA", "EUROPE2"]);
    assert_eq!(m.markets[1].description.as_deref(), Some("Asia (0000002)"));
    assert_eq!(m.markets[0].wug_file, None, "an empty value is no file");
    // the distinct packs, case-insensitively, in first-use order
    assert_eq!(m.ppm_files(), ["nse919.23a", "nse919.23b"]);
    let c = open(&MarketIniFormat, MARKET_INI, None);
    assert_eq!(c.outcome(), Outcome::Supported);
    // a section named only by the suffix is no market INI
    assert!(claims(b"[_RESTOREFILES]\r\nImageFile=x\r\n", None).is_empty());
}

#[test]
fn a_profile_word_is_eight_hex_digits_in_a_pp_file() {
    for (b, word) in [
        (&b"A30000D0"[..], 0xA300_00D0u32),
        (b"27210050\n", 0x2721_0050),
        (b"670200c0\r\n", 0x6702_00C0),
    ] {
        assert_eq!(profile_word(b).unwrap().word, word);
        assert_eq!(claims(b, Some("europe.pp")), vec![PP_DCT3]);
        assert!(claims(b, Some("europe.txt")).is_empty(), "the name decides");
        let c = open(&ProfileWordFormat, b, Some("x.PP"));
        assert_eq!(c.outcome(), Outcome::Supported);
    }
    for b in [&b"A30000D"[..], b"A30000D0 ", b"A30000D0\n\n", b"G30000D0", b""] {
        assert!(profile_word(b).is_none(), "{b:?}");
        assert!(claims(b, Some("x.pp")).is_empty());
    }
}

#[test]
fn a_flash_update_ini_lists_its_files_by_group() {
    let t = b";prommer update configuration file v. 9.99.000\r\n[ApplicationFiles]\r\nFPGA= p.mcs\r\n\
Application= p.bin\r\n[SecondaryBootFiles]\r\nFile1= s1.fia\r\nFileMode1= version\r\nFile2= s2.fia\r\n\
[AlgorithmFiles]\r\nFile1= a1.fia\r\nFileMode1= FORCE\r\n[DCT3Files]\r\nFile1= d.fia\r\nFileMode1= ask\r\n";
    assert_eq!(claims(t, None), vec![FLASHUPDATE_INI]);
    let u = FlashUpdateIni::from_ini(&Ini::parse(t)).unwrap();
    assert_eq!(
        (u.fpga.as_deref(), u.application.as_deref()),
        (Some("p.mcs"), Some("p.bin"))
    );
    assert_eq!(u.secondary_boot.len(), 2);
    assert_eq!(u.secondary_boot[1].mode, None);
    assert_eq!(u.algorithms[0].mode.as_deref(), Some("force"));
    assert_eq!(u.dct3[0].file, "d.fia");
    assert!(FlashUpdateIni::from_ini(&Ini::parse(b"[ApplicationFiles]\r\nFPGA=x\r\n")).is_none());
}

const PPU_TEXT: &[u8] = b"PRODUCT_PROFILE_PHONE_SETTINGS_V.1.0\r\n\r\nPHONE\r\n  TYPE\r\n    Model = \"XYZ-91\"\r\n\
  SETS\r\n    Count = 2\r\n  FEATURES\r\n    /* 1 \"hidden\" CHECKBOX; */\r\n    0   \"Codec\" COMBOBOX\r\n\
        0b0001 \"First\"\r\n        0b0010 \"Second\"\r\n    4   \"Slots\" EDITFIELD 1 12;\r\n\
    5   \"Feature X\" CHECKBOX;\r\n    9   \"Mode\" COMBOBOX 0 \"Off\" 1 \"On\";\r\n    11  \"Other\" SLIDER 1 2;\r\n";

#[test]
fn profiles_decode_by_their_dictionary() {
    assert_eq!(claims(PPU_TEXT, None), vec![PPU]);
    let d = dictionary(PPU_TEXT).unwrap();
    assert_eq!(
        (d.version.as_str(), d.model.as_deref(), d.sets),
        ("1.0", Some("XYZ-91"), Some(2))
    );
    let elements: Vec<u32> = d.features.iter().map(|f| f.element).collect();
    assert_eq!(elements, [0, 4, 5, 9, 11], "the commented-out element is not one");
    assert_eq!(
        d.features[0].kind,
        FeatureKind::ComboBox(vec![(1, "First".into()), (2, "Second".into())])
    );
    assert_eq!(d.features[1].kind, FeatureKind::EditField(1, 12));
    assert_eq!(d.features[4].kind, FeatureKind::Other("SLIDER".into()));
    let c = open(&ngfxe_fmt_dp::profile::PpuFormat, PPU_TEXT, None);
    assert_eq!(c.outcome(), Outcome::Supported);

    let pp = b"[Product Profile #{00000000-0000-0000-0000-000000000001}]\r\nSETS 2\r\nELEMENTS 4\r\n\r\nSET 1\r\n\
0 2\r\n4 6\r\n9 1\r\n12 7\r\nSET 2\r\n0 0b1\r\n";
    assert_eq!(claims(pp, None), vec![PP]);
    let p = profile(pp).unwrap();
    assert_eq!(p.guid.as_deref(), Some("{00000000-0000-0000-0000-000000000001}"));
    assert_eq!((p.sets, p.elements, p.values.len()), (2, 4, 2));
    let one = decode(&p, 1, &d);
    assert_eq!(one[0].label.as_deref(), Some("Second"));
    assert_eq!((one[1].name.as_deref(), one[1].label.as_deref()), (Some("Slots"), None));
    assert_eq!(one[2].label.as_deref(), Some("On"));
    assert_eq!(
        (one[3].name.as_deref(), one[3].value),
        (None, 7),
        "an element the dictionary lacks"
    );
    assert_eq!(decode(&p, 2, &d)[0].label.as_deref(), Some("First"));
    assert!(decode(&p, 3, &d).is_empty());
    // a value line before SETS, or a malformed number, is no profile
    assert!(profile(b"0 1\r\nSETS 1\r\n").is_none());
    assert!(profile(b"SETS 1\r\nSET 1\r\n0 zz\r\n").is_none());
}

#[test]
fn nfp_manifests_keep_no_password() {
    // (no source line starts with the password key: the content guard's `password` reads every line of the tree)
    let header = b"[Information]\r\nVersion=2.0\r\nMcuVersion=X100V0200.nep\r\nExpiration=\r\n\
UseCount=0\r\nPassword=synthetic-password-value\r\n[FlashDevice]\r\nSoftwareVersion=02.00.001\r\n\
[Files]\r\nFlashFile=X100V0200.nep\r\nPPMFile=X100V0200.lxy\r\nEraseFile=X100V0200_p_erase.bb\r\nContentPackageFile=X100V0200.ucp\r\n\
[TuningTemplate]\r\nBRANCH=branch.tun\r\nDEFAULT=default.tun\r\n[TransitionMap]\r\n[Description]\r\n";
    assert_eq!(claims(header, Some("Header.txt")), vec![NFP_HEADER]);
    let h = NfpHeader::from_ini(&Ini::parse(header)).unwrap();
    assert_eq!(h.mcu_version.as_deref(), Some("X100V0200.nep"));
    assert_eq!(h.content_file.as_deref(), Some("X100V0200.ucp"));
    assert_eq!(h.expiration, None);
    assert_eq!(
        h.tuning,
        [
            ("BRANCH".into(), "branch.tun".into()),
            ("DEFAULT".into(), "default.tun".into())
        ]
    );
    let pw = h.password.unwrap();
    assert_eq!(pw.len, "synthetic-password-value".len());
    // the traces are the length and a digest prefix; nothing printable holds the value
    let shown = format!("{h:?}");
    assert!(!shown.contains("synthetic-password-value") && !shown.contains("password-value"));
    assert_eq!(h.software_version.as_deref(), Some("02.00.001"));
    let c = open(&NfpHeaderFormat, header, None);
    assert_eq!(c.outcome(), Outcome::Supported);

    let idx = b"MODEL 1234\r\nTYPE XY-91\r\nPP9 1\r\nPP18 0\r\nPRI x.pri\r\nPRL x.prl\r\nUCP x.ucp\r\n\
UTICERT uti.cer,X509,2,0\r\nJAVACERT1 j.cer,X509,4,0\r\n";
    assert_eq!(claims(idx, Some("index.txt")), vec![NFP_INDEX]);
    let i = index(idx).unwrap();
    assert_eq!(i.entries.len(), 9);
    assert_eq!(i.get("uticert"), Some("uti.cer,X509,2,0"));
    assert_eq!(i.get("TYPE"), Some("XY-91"));
    let c = open(&NfpIndexFormat, idx, None);
    assert_eq!(c.outcome(), Outcome::Supported);
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]

    #[test]
    fn configuration_text_mutated_never_panics(
        which in 0usize..5,
        cut in any::<usize>(),
        flips in prop::collection::vec((any::<usize>(), any::<u8>()), 0..12),
    ) {
        let base: &[u8] = match which {
            0 => MARKET_INI,
            1 => PPU_TEXT,
            2 => b"SETS 1\r\nELEMENTS 2\r\nSET 1\r\n0 1\r\n4 0x10\r\n",
            3 => b"[Information]\r\nPassword=p\r\n[Files]\r\nFlashFile=a.nep\r\n",
            _ => b"MODEL 1\r\nTYPE XY-1\r\n",
        };
        let mut b = base.to_vec();
        for (at, x) in flips {
            let at = at % b.len();
            b[at] ^= x.max(1);
        }
        b.truncate(cut % (b.len() + 1));
        let d = DefaultCtx::with_limits(ngfxe_testkit::fuzz_limits());
        for f in ngfxe_fmt_dp::formats() {
            for c in probe(f.as_ref(), &b, Some("x.pp")) {
                if let Ok(container) = f.open(&Memory::source(b.clone()), &c, &d.ctx()) {
                    let _ = container.outcome();
                }
            }
        }
        let ini = Ini::parse(&b);
        let _ = (MarketIni::from_ini(&ini), FlashUpdateIni::from_ini(&ini), NfpHeader::from_ini(&ini));
        let _ = (profile_word(&b), index(&b), profile(&b));
        if let Some(dict) = dictionary(&b)
            && let Some(p) = profile(&b)
        {
            let _ = decode(&p, 1, &dict);
        }
    }
}
