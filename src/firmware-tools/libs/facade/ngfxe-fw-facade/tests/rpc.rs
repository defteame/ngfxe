// SPDX-License-Identifier: MPL-2.0

//! The request dispatcher and the die inspection on a synthesised die (`ngfxe-testkit`'s builders, the static die
//! of `ngfxe-fw-write`'s tests: an MCU image with its PMM tables and banner, a language pack at `+0x8C`, a virgin PMM):
//! its map, the die checks as a finished die answers them, every byte of a file answered whatever it holds, the lifecycle
//! rule (one terminal per request, the cancelled one included).

use std::sync::Arc;

use ngfxe_bytes::Memory;
use ngfxe_fw_core::Error;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::die::{DieSize, DieSpec, McuInput, UnitData, WindowInput, WindowMode};
use ngfxe_fw_facade::rpc::{Opened, Opener, Server};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_fw_proto::die::RegionKind;
use ngfxe_fw_proto::{
    Answer, Body, ByteRange, Event, OriginKindDto, Page, PrivacyDto, Request, RootSpec, Status, Terminal, VerdictDto,
};
use ngfxe_testkit::synth::die::{MCU_AREAS, PM, PPM_AREAS, RUNS, WINDOW_BASE, mcu, ppm};
use ngfxe_testkit::synth::mcu::BASE;

/// A 16 MiB die: the kit's MCU image, its window at `0x01800000` and a PMM of two records, assembled by the facade.
/// The tests crate's `tests/src/synth_die.rs` and the studio's `tests/support/mod.rs` assemble the same die, each a
/// copy: the kit never links the code under test, and no test crate reaches all three. Each is held to the kit's
/// `DIE_SHA256`.
fn die() -> Vec<u8> {
    let (m, w) = (mcu(), ppm());
    // two records, as the writer's own tests lay them (a virgin store needs a real build's geometry)
    let p = ngfxe_fw_facade::pm::import(&m, &ngfxe_fw_facade::pm::read(PM), &Default::default()).unwrap();
    let spec = DieSpec {
        base: BASE,
        size: DieSize::Auto,
        mcu: McuInput {
            plain: &m,
            runs: Some(&RUNS),
            erase_areas: Some(&MCU_AREAS),
        },
        window: Some(WindowInput {
            bytes: &w,
            base: WINDOW_BASE,
            erase_areas: Some(&PPM_AREAS),
            mode: WindowMode::Ppm,
        }),
        pmm: Some(&p),
        unit: UnitData::default(),
        blobs: &[],
    };
    ngfxe_fw_facade::die::assemble(&spec).unwrap().image
}

#[test]
fn the_die_is_the_one_the_kit_pins() {
    let digest = ngfxe_digest::sha256_hex(&die()).to_string();
    assert_eq!(digest, ngfxe_testkit::synth::die::DIE_SHA256);
}

/// Serves named in-memory files.
struct Files(Vec<(String, Arc<Vec<u8>>)>);

impl Opener for Files {
    fn open(&self, root: &RootSpec) -> Result<Opened, Error> {
        let RootSpec::HostPath { path } = root else {
            return Err(Error::NotFound);
        };
        let (name, b) = self.0.iter().find(|(n, _)| n == path).ok_or(Error::NotFound)?;
        Ok(Opened {
            source: Memory::source(b.to_vec()),
            name: name.clone(),
        })
    }
}

fn server(files: Vec<(&str, Vec<u8>)>) -> Server {
    let s = Session::new(Config::default(), HostServices::default()).unwrap();
    Server::new(
        s,
        Box::new(Files(
            files.into_iter().map(|(n, b)| (n.to_owned(), Arc::new(b))).collect(),
        )),
    )
}

fn ask(s: &Server, r: Request) -> (Answer, Vec<Event>) {
    let d = DefaultCtx::default();
    let mut events = Vec::new();
    let a = s.dispatch(&r, &d.ctx(), &mut |e| events.push(e));
    (a, events)
}

fn ok(a: &Answer) -> &Body {
    match &a.terminal {
        Terminal::Ok(r) => &r.body,
        Terminal::Err(e) => panic!("{:?}: {}", e.status, e.message),
    }
}

#[test]
fn a_synthetic_die_is_mapped_and_checked_as_a_finished_die() {
    let d = die();
    assert_eq!(d.len(), 0x0100_0000);
    let r = ngfxe_fw_facade::die::inspect(&d).expect("a DCT-4 die");
    assert_eq!((r.kind.as_str(), r.base, r.size), ("die", 0x0100_0000, 0x0100_0000));
    let kinds: Vec<RegionKind> = r.regions.iter().map(|x| x.kind).collect();
    assert_eq!(&kinds[..3], [RegionKind::Mcu, RegionKind::Hole, RegionKind::Erased]);
    assert!(
        kinds.contains(&RegionKind::Ppm) && kinds.contains(&RegionKind::Pmm),
        "{kinds:?}"
    );
    // the regions tile the die, in address order (the hole sits inside the MCU)
    let top: Vec<_> = r.regions.iter().filter(|x| x.kind != RegionKind::Hole).collect();
    assert_eq!(top.first().unwrap().range.start, 0);
    assert_eq!(top.last().unwrap().range.end, 0x0100_0000);
    for w in top.windows(2) {
        assert_eq!(w[0].range.end, w[1].range.start, "{:?} then {:?}", w[0].kind, w[1].kind);
    }
    let win = r.regions.iter().find(|x| x.kind == RegionKind::Ppm).unwrap();
    assert_eq!((win.address, win.range.start), (0x0180_0000, 0x80_0000));
    let v = |id: &str| r.checks.iter().find(|c| c.id == id).unwrap().verdict;
    assert_eq!(r.checks.len(), 12);
    for id in [
        "size",
        "hole",
        "plaintext-guard",
        "checksum",
        "entry",
        "window",
        "pmm-pages",
        "pairing",
        "span",
    ] {
        assert_eq!(v(id), VerdictDto::Pass, "{id}: {:?}", r.checks);
    }
    for id in ["erase-areas", "overlap", "unit-data"] {
        assert_eq!(v(id), VerdictDto::NotApplicable, "{id}");
    }
    let pmm = r.pmm.as_ref().unwrap();
    assert!(pmm.records > 0 && pmm.used_pages > 0 && pmm.errors == 0, "{pmm:?}");
    assert_eq!(r.window.as_ref().map(|w| w.kind.as_str()), Some("ppm"));
    // a phone's own data, by its regions
    let own = r.regions.iter().filter(|x| x.privacy == PrivacyDto::UnitData);
    assert!(own.clone().count() > 1);
    assert!(
        own.clone()
            .all(|x| matches!(x.kind, RegionKind::Hole | RegionKind::Pmm))
    );
    // a programmed hole: the hole check says so
    let mut dumped = d.clone();
    dumped[0x2C..0x3A].copy_from_slice(b"FAID-SYNTHETIC");
    let j = ngfxe_fw_facade::die::inspect(&dumped).unwrap();
    let hole = j.checks.iter().find(|c| c.id == "hole").unwrap();
    assert_eq!(hole.verdict, VerdictDto::Fail);
    assert!(!hole.detail.contains("SYNTHETIC"), "a check never quotes unit data");
    // an MCU image alone: the MCU's checks, the die's not applicable
    let m = mcu();
    let k = ngfxe_fw_facade::die::inspect(&m).unwrap();
    assert_eq!(k.kind, "mcu-image");
}

/// The whole of the open root `name`, as reads give it.
fn read_whole(s: &Server, name: &str, len: usize) -> Vec<u8> {
    (0..len as u64)
        .step_by(1 << 20)
        .flat_map(|at| {
            let r = Request::Read {
                path: name.into(),
                range: ByteRange::new(at, at + (1 << 20)),
            };
            let (mut a, _) = ask(s, r);
            assert!(matches!(ok(&a), Body::Read(_)));
            a.data.remove(0)
        })
        .collect()
}

/// Whatever a file is, its bytes are answered as they are, read and exported: the 3220's sector store, a region of its
/// own, with a person's pictures; a little-endian phone's whole NOR, and a NAND, whose stores are not read; a list of
/// phones' codes; a package's header with a password in it.
#[test]
fn a_file_s_bytes_are_answered_whole() {
    use ngfxe_testkit::synth::{cnt, fat, phone, tiku};
    let gallery = fat::volume(&fat::FatSpec::phone(vec![fat::FatFile::new(
        "predefphotos/a.jpg",
        &[0xA7; 3000],
    )]));
    let nor = phone::phone(&phone::PhoneSpec {
        sectors: cnt::store(&cnt::slots_of(&gallery)),
        ..phone::PhoneSpec::default()
    })
    .die;
    let map = ngfxe_fw_facade::die::inspect(&nor).unwrap();
    let store = map.regions.iter().find(|r| r.kind == RegionKind::Sectors).unwrap();
    assert_eq!((store.address, store.range.end), (phone::SECTORS_BASE, 0xA0_0000));
    assert_eq!(store.privacy, PrivacyDto::UnitData);

    // a TIKU image with a page of the permanent memory behind it
    let mut tiku = tiku::image(&tiku::TikuSpec::typical(3));
    tiku.resize(tiku.len().next_multiple_of(0x1_0000) + 0x1_0000, 0xA7);
    let page = tiku.len() - 0x1_0000;
    tiku[page..page + 4].copy_from_slice(&[0xF0, 0xF0, 0x02, 0x00]);
    let mut nand = vec![0xA7; 64 * 528];
    nand[16 * 528..16 * 528 + 6].copy_from_slice(b"SSR200");
    let header = b"[Information]\r\nVersion=1.0\r\nMcuVersion=S1.nep\r\nPassword=synthetic-secret\r\n[FlashDevice]\r\n\
                   SoftwareVersion=01.00.001\r\n[Files]\r\nFlashFile=S1.nep\r\n";

    let media = [
        ("a.nor", nor),
        ("b.nor", tiku),
        ("b.nand", nand),
        ("units.psw", b"350000000000000;1;12345\r\n".to_vec()),
        ("Header.txt", header.to_vec()),
    ];
    let s = server(media.to_vec());
    for (name, bytes) in &media {
        let root = RootSpec::HostPath { path: (*name).into() };
        ok(&ask(&s, Request::Open { root }).0);
        assert!(read_whole(&s, name, bytes.len()) == *bytes, "{name}, read");
        let whole = Request::Export {
            path: (*name).into(),
            range: None,
        };
        assert!(ask(&s, whole).0.data[0] == *bytes, "{name}, exported");
    }
}

#[test]
fn the_server_opens_lists_reads_identifies_and_exports() {
    let d = die();
    let s = server(vec![("synthetic.nor", d.clone())]);
    // open: the root, interpreted, its parts as views
    let (a, _) = ask(
        &s,
        Request::Open {
            root: RootSpec::HostPath {
                path: "synthetic.nor".into(),
            },
        },
    );
    let Body::Node(root) = ok(&a) else { panic!() };
    assert_eq!(root.path, "synthetic.nor");
    assert_eq!(root.size, Some(0x0100_0000));
    let info = root.info.as_ref().unwrap();
    assert_eq!(info.format.as_ref().unwrap().id, "phone.dct4-nor");
    assert_eq!(info.children, Some(4));
    let (a, _) = ask(
        &s,
        Request::Children {
            path: root.path.clone(),
            page: Page::default(),
        },
    );
    let Body::Listing(l) = ok(&a) else { panic!() };
    let names: Vec<&str> = l.records.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["@fm", "@pmm", "@window", "@mcu"]);
    // identify: the CLI's record
    let (a, _) = ask(
        &s,
        Request::Identify {
            path: root.path.clone(),
        },
    );
    let Body::Identify(id) = ok(&a) else { panic!() };
    assert_eq!(id.size, Some(0x0100_0000));
    let m = id.mcu.as_ref().expect("MCU facts");
    assert_eq!(m.ppm_base.as_deref(), Some("0x01800000"));
    assert!(m.e1.ident.starts_with("OK|"), "{:?}", m.e1);
    // the die map
    let (a, _) = ask(
        &s,
        Request::Die {
            path: root.path.clone(),
        },
    );
    let Body::Die(map) = ok(&a) else { panic!() };
    let pmm = map.regions.iter().find(|r| r.kind == RegionKind::Pmm).unwrap().range;
    // a read inside the PMM: the die's own bytes
    let range = ByteRange::new(pmm.start, pmm.start + 0x1_0000);
    let (a, _) = ask(
        &s,
        Request::Read {
            path: root.path.clone(),
            range,
        },
    );
    assert!(matches!(ok(&a), Body::Read(b) if b.range == range && b.holes.is_empty()));
    let part = &d[range.start as usize..range.end as usize];
    assert_eq!(a.data[0], part);
    // an export: progress events, then one terminal
    let (a, events) = ask(
        &s,
        Request::Export {
            path: root.path.clone(),
            range: None,
        },
    );
    let Body::Export(x) = ok(&a) else { panic!() };
    assert_eq!(a.data[0], d, "the die whole");
    assert_eq!(x.sha256, ngfxe_digest::Hex(&ngfxe_digest::sha256(&d)).to_string());
    assert_eq!(x.name, "synthetic.nor");
    assert!(events.len() >= 2, "progress of a 16 MiB export");
    let (a, _) = ask(
        &s,
        Request::Export {
            path: root.path.clone(),
            range: Some(range),
        },
    );
    assert_eq!(a.data[0], part);
    // a node that is not there, a die request on a non-image: one error terminal each
    let (a, _) = ask(
        &s,
        Request::Info {
            path: "synthetic.nor!/nothing".into(),
        },
    );
    assert!(matches!(&a.terminal, Terminal::Err(e) if e.status == Status::NotFound || e.status == Status::InvalidArg));
    // a request whose context is cancelled ends with the cancelled terminal
    let dctx = DefaultCtx::default();
    dctx.cancel.cancel();
    let a = s.dispatch(&Request::Capabilities, &dctx.ctx(), &mut |_| {});
    assert!(a.terminal.is_cancelled());
    // close: the root's nodes go
    let (a, _) = ask(
        &s,
        Request::Close {
            path: root.path.clone(),
        },
    );
    assert!(matches!(ok(&a), Body::Ack));
    let (a, _) = ask(
        &s,
        Request::Info {
            path: root.path.clone(),
        },
    );
    assert!(matches!(a.terminal, Terminal::Err(_)));
}

#[test]
fn a_pm_file_is_labelled_a_phone_s_own_data_and_read_whole() {
    let pm = b"[1]\r\n0=0102\r\n[5]\r\n0=11223344\r\n".to_vec();
    let s = server(vec![("unit.pm", pm.clone())]);
    let (a, _) = ask(
        &s,
        Request::Open {
            root: RootSpec::HostPath { path: "unit.pm".into() },
        },
    );
    let Body::Node(root) = ok(&a) else { panic!() };
    assert_eq!(
        root.info
            .as_ref()
            .and_then(|i| i.format.as_ref())
            .map(|f| f.id.as_str()),
        Some("pm.pm-file")
    );
    assert_eq!(root.privacy, PrivacyDto::UnitData);
    let (a, _) = ask(
        &s,
        Request::Read {
            path: root.path.clone(),
            range: ByteRange::new(0, 1 << 20),
        },
    );
    let Body::Read(b) = ok(&a) else { panic!() };
    assert_eq!(b.range.end, pm.len() as u64, "clamped to the node");
    assert_eq!(a.data[0], pm);
}

/// A decoded node names its codec by its id, as the studio's origin line says it (`via deflate`), never by the Rust
/// type's Debug form.
#[test]
fn a_decoded_node_names_its_codec_by_its_id() {
    let gz = ngfxe_testkit::synth::dct3::gzip_member(b"a member the gzip holds", Some("note.txt"), 0);
    let s = server(vec![("note.txt.gz", gz)]);
    let (a, _) = ask(
        &s,
        Request::Open {
            root: RootSpec::HostPath {
                path: "note.txt.gz".into(),
            },
        },
    );
    let Body::Node(root) = ok(&a) else { panic!() };
    let (a, _) = ask(
        &s,
        Request::Children {
            path: root.path.clone(),
            page: Page::default(),
        },
    );
    let Body::Listing(l) = ok(&a) else { panic!() };
    let decoded = l
        .records
        .iter()
        .find(|r| r.origin.kind == OriginKindDto::Decoded)
        .unwrap_or_else(|| panic!("a decoded member among {:?}", l.records));
    assert_eq!(decoded.origin.via.as_deref(), Some("deflate"));
}
