// SPDX-License-Identifier: MPL-2.0

//! The request dispatcher and the die inspection on a synthesised die (`ngfxe-testkit`'s builders, the static die
//! of `ngfxe-fw-write`'s tests: an MCU image with its PMM tables and banner, a language pack at `+0x8C`, a virgin PMM):
//! its map, the die checks as a finished die answers them, the unit data masked at the protocol boundary unless
//! revealed, the lifecycle rule (one terminal per request, the cancelled one included).

use std::sync::Arc;

use ngfxe_bytes::{Memory, Source};
use ngfxe_fw_core::Error;
use ngfxe_fw_core::ctx::DefaultCtx;
use ngfxe_fw_facade::die::{DieSize, DieSpec, McuInput, UnitData, WindowInput, WindowMode};
use ngfxe_fw_facade::rpc::{Opener, Server};
use ngfxe_fw_facade::{Config, HostServices, Session};
use ngfxe_fw_proto::die::RegionKind;
use ngfxe_fw_proto::{Answer, Body, Event, OriginKindDto, Page, Request, RootSpec, Status, Terminal, VerdictDto};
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
    fn open(&self, root: &RootSpec) -> Result<(Source, String), Error> {
        let RootSpec::HostPath { path } = root else {
            return Err(Error::NotFound);
        };
        let (name, b) = self.0.iter().find(|(n, _)| n == path).ok_or(Error::NotFound)?;
        Ok((Memory::source(b.to_vec()), name.clone()))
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
    let i = ngfxe_fw_facade::die::inspect(&d).expect("a DCT-4 die");
    let r = &i.report;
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
    // unit data: the PMM's record data, never the live records' headers; the erased hole is not unit data
    assert!(!i.unit_data.is_empty());
    assert!(
        i.unit_data.iter().all(|u| u.range.start >= 0xA0_0000),
        "{:?}",
        i.unit_data.first()
    );
    // a programmed hole is unit data, and the hole check says so
    let mut dumped = d.clone();
    dumped[0x2C..0x3A].copy_from_slice(b"FAID-SYNTHETIC");
    let j = ngfxe_fw_facade::die::inspect(&dumped).unwrap();
    assert_eq!(j.unit_data.first().map(|u| u.range.clone()), Some(0x2C..0x64));
    let hole = j.report.checks.iter().find(|c| c.id == "hole").unwrap();
    assert_eq!(hole.verdict, VerdictDto::Fail);
    assert!(!hole.detail.contains("SYNTHETIC"), "a check never quotes unit data");
    // an MCU image alone: the MCU's checks, the die's not applicable
    let m = mcu();
    let k = ngfxe_fw_facade::die::inspect(&m).unwrap();
    assert_eq!(k.report.kind, "mcu-image");
}

#[test]
fn the_server_opens_lists_reads_identifies_and_exports_masking_unit_data() {
    let d = die();
    let s = server(vec![("synthetic.nor", d.clone())]);
    // open: the root, interpreted, no children in the VFS graph (a die is a flat image)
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
    assert_eq!(info.children, Some(0));
    let (a, _) = ask(
        &s,
        Request::Children {
            path: root.path.clone(),
            page: Page::default(),
        },
    );
    let Body::Listing(l) = ok(&a) else { panic!() };
    assert_eq!(l.total, 0);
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
    // a read inside the PMM: masked unless revealed, the masked ranges listed, the rest as it is
    let range = ngfxe_fw_proto::ByteRange::new(pmm.start, pmm.start + 0x1_0000);
    let read = |reveal| {
        let (a, _) = ask(
            &s,
            Request::Read {
                path: root.path.clone(),
                range,
                reveal,
            },
        );
        let Body::Read(b) = ok(&a).clone() else { panic!() };
        (b, a.data.into_iter().next().unwrap())
    };
    let (masked, bytes) = read(false);
    assert!(!masked.masked.is_empty());
    let (open, raw) = read(true);
    assert!(open.masked.is_empty());
    let (s0, e0) = (range.start as usize, range.end as usize);
    assert_eq!(raw, d[s0..e0], "revealed: the die's own bytes");
    assert_ne!(bytes, raw, "masked: the record data zeroed");
    for m in &masked.masked {
        let (a, b) = (
            (m.range.start - range.start) as usize,
            (m.range.end - range.start) as usize,
        );
        assert!(bytes[a..b].iter().all(|x| *x == 0), "{:?}", m.range);
    }
    // outside the masks the bytes are the die's
    let masked_at = |o: u64| masked.masked.iter().any(|m| m.range.contains(o));
    for o in (range.start..range.end).step_by(97) {
        if !masked_at(o) {
            assert_eq!(bytes[(o - range.start) as usize], d[o as usize]);
        }
    }
    // an export: progress events, then one terminal; masked unless revealed
    let (a, events) = ask(
        &s,
        Request::Export {
            path: root.path.clone(),
            range: None,
            reveal: true,
        },
    );
    let Body::Export(x) = ok(&a) else { panic!() };
    assert_eq!(a.data[0], d, "revealed: the die whole");
    assert_eq!(x.sha256, ngfxe_digest::Hex(&ngfxe_digest::sha256(&d)).to_string());
    assert_eq!(x.name, "synthetic.nor");
    assert!(events.len() >= 2, "progress of a 16 MiB export");
    let (a, _) = ask(
        &s,
        Request::Export {
            path: root.path.clone(),
            range: Some(range),
            reveal: false,
        },
    );
    assert!(matches!(ok(&a), Body::Export(x) if !x.masked.is_empty()));
    assert_eq!(a.data[0], bytes, "an export masks as a read does");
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
fn a_pm_file_is_unit_data_whole() {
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
    let (a, _) = ask(
        &s,
        Request::Read {
            path: root.path.clone(),
            range: ngfxe_fw_proto::ByteRange::new(0, 1 << 20),
            reveal: false,
        },
    );
    let Body::Read(b) = ok(&a) else { panic!() };
    assert_eq!(b.range.end, pm.len() as u64, "clamped to the node");
    assert_eq!(b.masked.len(), 1);
    assert!(a.data[0].iter().all(|x| *x == 0), "every value masked");
}

#[test]
fn credentials_are_masked_even_when_revealed() {
    let header = b"[Information]\r\nVersion=1.0\r\nMcuVersion=S1.nep\r\nPassword=synthetic-secret\r\n[FlashDevice]\r\n\
                   SoftwareVersion=01.00.001\r\n[Files]\r\nFlashFile=S1.nep\r\n"
        .to_vec();
    let psw = b"350000000000000;1;12345\r\n".to_vec();
    let s = server(vec![("Header.txt", header.clone()), ("units.psw", psw.clone())]);
    for (name, reveal) in [("Header.txt", false), ("Header.txt", true), ("units.psw", true)] {
        let (a, _) = ask(
            &s,
            Request::Open {
                root: RootSpec::HostPath { path: name.into() },
            },
        );
        // the second open of a name answers an error; the root is open either way
        let _ = a;
        let (a, _) = ask(
            &s,
            Request::Read {
                path: name.into(),
                range: ngfxe_fw_proto::ByteRange::new(0, 4096),
                reveal,
            },
        );
        let Body::Read(b) = ok(&a) else { panic!() };
        assert!(
            b.masked.iter().all(|m| m.class == ngfxe_fw_proto::PrivacyDto::Secret),
            "{name}: {:?}",
            b.masked
        );
        let text = String::from_utf8_lossy(&a.data[0]).into_owned();
        assert!(
            !text.contains("synthetic-secret") && !text.contains("12345"),
            "{name}: {text}"
        );
        if name == "Header.txt" {
            assert!(
                text.contains("FlashFile=S1.nep"),
                "the rest of the header stays: {text}"
            );
            let v = header.windows(8).position(|w| w == b"Password").unwrap() + 9;
            assert_eq!(b.masked[0].range.start, v as u64, "the value, not the key");
        } else {
            assert!(a.data[0].iter().all(|x| *x == 0), "a .psw list whole");
        }
    }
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
