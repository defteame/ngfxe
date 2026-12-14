// SPDX-License-Identifier: MPL-2.0

//! A phone's NOR as read off the chip (`ngfxe_fw_facade::nor`), on phones made in code: a flash image enciphered as the
//! phone stores it, with the phone's own data in the hole, is told by its structure and unscrambled back byte for byte;
//! a flash image in plaintext is none; one that does not verify, or whose language pack is not in plain, is refused; a
//! session opens it to `@die`, the flash image, which reads as a phone's; identify tells it by its MCU's identity, its
//! language pack beside; the dispatcher exports the flash image under the NOR's name.

use ngfxe_bytes::Memory;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_core::{Error, KeyMethod, KeyState, Outcome};
use ngfxe_fw_facade::nor::{DCT4_NOR_STORED, DIE, is_stored, unscramble};
use ngfxe_fw_facade::rpc::{Opened, Opener, Server};
use ngfxe_fw_facade::{Config, HostServices, Session, package};
use ngfxe_fw_proto::identify::IdentityFacts;
use ngfxe_fw_proto::{Body, Request, RootSpec, Terminal};
use ngfxe_testkit::rng::Rng;
use ngfxe_testkit::synth::crypt::encrypt;
use ngfxe_testkit::synth::die::ppm;
use ngfxe_testkit::synth::phone::{FileSpec, PhoneSpec, phone};

const BASE: u32 = 0x0100_0000;

/// Sentinels where a phone keeps its own data in the hole (`+0x2C`, 56 bytes): FAID and the PM-208 mirror.
fn unit() -> Vec<u8> {
    (0..0x38u8).map(|i| i ^ 0x5A).collect()
}

/// A phone's flash image as ngfxe runs it, its own data in the hole; `window`: with its language pack.
fn image(window: bool) -> Vec<u8> {
    let mut d = phone(&PhoneSpec {
        files: vec![FileSpec::new("Gallery/Zanzibar.txt", 1, b"Zanzibar")],
        window: if window { ppm() } else { Vec::new() },
        ..PhoneSpec::default()
    })
    .die;
    d[0x2C..0x64].copy_from_slice(&unit());
    d
}

/// The MCU's span by its end pointer.
fn span(d: &[u8]) -> usize {
    let end = u32::from_be_bytes([d[0xFC], d[0xFD], d[0xFE], d[0xFF]]);
    (end - BASE + 1) as usize
}

/// `d` as the chip stores it: its first `n` bytes from `+0x84` enciphered under `key` (the testkit's reference cipher).
fn enciphered(d: &[u8], key: u16, n: usize) -> Vec<u8> {
    let mut s = d.to_vec();
    encrypt(&mut s[..n], BASE, key, 0x84, &[]);
    s
}

/// `d` as the chip stores it: the MCU's span enciphered.
fn stored(d: &[u8], key: u16) -> Vec<u8> {
    enciphered(d, key, span(d))
}

#[test]
fn a_nor_as_read_is_unscrambled_to_its_flash_image_byte_for_byte() {
    let d = image(true);
    let mut r = Rng::seeded(0x0D1E);
    for _ in 0..3 {
        let s = stored(&d, r.u16());
        assert_ne!(s[0x84..0x8C], [0xFF; 8], "the anchor is ciphertext");
        assert!(is_stored(&s, s.len() as u64));
        let u = unscramble(&s).unwrap();
        assert_eq!(u.span as usize, span(&d));
        assert!(u.die == d, "the flash image, the hole's own data kept");
        assert_eq!(u.report.outcome, Outcome::Supported);
        assert_eq!(u.report.key, KeyState::Recovered(KeyMethod::Anchor4));
        assert!(ngfxe_fw_facade::decrypt::checksum_closes(&u.report));
    }
}

#[test]
fn a_flash_image_in_plaintext_or_a_part_of_a_chip_is_no_nor_as_read() {
    let d = image(true);
    assert!(!is_stored(&d, d.len() as u64), "plaintext: a flash image");
    assert!(matches!(unscramble(&d), Err(Error::Unsupported { .. })));
    let s = stored(&d, 0x1234);
    assert!(!is_stored(&s[..8 << 20], 12 << 20), "not a whole chip");
    assert!(!is_stored(&s[..0x80], s.len() as u64), "no header");
    let mut other = s.clone();
    other[0x28..0x2C].copy_from_slice(b"Peak");
    assert!(!is_stored(&other, other.len() as u64), "no DCT-4 header");
}

#[test]
fn a_nor_that_does_not_verify_or_whose_pack_is_not_plain_is_refused() {
    let d = image(true);
    // a byte of the MCU changed: its checksum does not close, no key verifies
    let mut s = stored(&d, 0x4321);
    s[0x1_0000] ^= 0x10;
    assert!(is_stored(&s, s.len() as u64));
    assert!(matches!(unscramble(&s), Err(Error::Encrypted { .. })));
    // no language pack where the header names the window
    let bare = stored(&image(false), 0x4321);
    let why = unscramble(&bare).unwrap_err().to_string();
    assert!(why.contains("no language pack in plain"), "{why}");
    // an end pointer past the chip
    let mut far = d.clone();
    far[0xFC..0x100].copy_from_slice(&0x0200_0000u32.to_be_bytes());
    let why = unscramble(&enciphered(&far, 0x4321, span(&d))).unwrap_err().to_string();
    assert!(why.contains("end pointer"), "{why}");
}

#[test]
fn a_session_opens_it_to_its_flash_image_and_identify_tells_it_by_its_mcu() {
    let d = image(true);
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let ctx = DefaultCtx::default();
    let c = ctx.ctx();
    let n = s
        .open_source(Memory::source(stored(&d, 0x0BAD)), "read.bin", &c)
        .unwrap();
    let f = s.interpretation(n, &c).unwrap().map(|f| f.format);
    assert_eq!(f, Some(DCT4_NOR_STORED));
    assert_eq!(s.outcome(n, &c).unwrap(), Outcome::Supported);
    let kids = s.children(n, &c).unwrap();
    assert_eq!(kids.len(), 1);
    let die = kids[0];
    assert_eq!(s.path_of(die).unwrap().as_str(), format!("read.bin!/@{DIE}"));
    assert!(package::bytes(&s, die).unwrap() == d);
    let image = s.interpretation(die, &c).unwrap().map(|f| f.format.as_str().to_owned());
    assert_eq!(
        image.as_deref(),
        Some(ngfxe_fw_proto::phone::DCT4_NOR),
        "the flash image is a phone's"
    );
    // the MCU's own identity, not the language pack's banner; the pack beside it
    let r = ngfxe_fw_facade::identify::record(&s, n, "read.bin", &c).unwrap();
    let m = r.mcu.unwrap();
    assert!(
        matches!(&m.identity, IdentityFacts::Found { version, product, .. } if version == "z9.99" && product == "ZZ-0"),
        "{:?}",
        m.identity
    );
    assert_eq!(m.span, span(&d) as u32);
    assert_eq!(r.pack.map(|p| p.kind).as_deref(), Some("language"));
}

/// Serves one in-memory file as the root `read.bin`.
struct One(Vec<u8>);

impl Opener for One {
    fn open(&self, root: &RootSpec) -> Result<Opened, Error> {
        match root {
            RootSpec::HostPath { path } if path == "read.bin" => Ok(Opened {
                source: Memory::source(self.0.clone()),
                name: path.clone(),
            }),
            _ => Err(Error::NotFound),
        }
    }
}

#[test]
fn its_flash_image_is_exported_whole_under_the_nor_s_name() {
    let d = image(true);
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    let server = Server::new(s, Box::new(One(stored(&d, 0x7A11))));
    let ctx = DefaultCtx::default();
    let ask = |r: Request| server.dispatch(&r, &ctx.ctx(), &mut |_| {});
    let open = ask(Request::Open {
        root: RootSpec::HostPath {
            path: "read.bin".into(),
        },
    });
    assert!(matches!(open.terminal, Terminal::Ok(_)));
    let mut a = ask(Request::Export {
        path: format!("read.bin!/@{DIE}"),
        range: None,
    });
    let Terminal::Ok(r) = &a.terminal else {
        panic!("not exported")
    };
    let Body::Export(x) = &r.body else {
        panic!("not an export")
    };
    assert_eq!(x.name, "read flash image.nor");
    assert!(a.data.remove(0) == d, "the flash image, whole");
    // the NOR itself keeps its own name
    let a = ask(Request::Export {
        path: "read.bin".into(),
        range: None,
    });
    let Terminal::Ok(r) = &a.terminal else {
        panic!("not exported")
    };
    let Body::Export(x) = &r.body else {
        panic!("not an export")
    };
    assert_eq!(x.name, "read.bin");
}
