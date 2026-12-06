// SPDX-License-Identifier: MPL-2.0

//! The explorer over the real native backend on synthesised inputs (`support`): a die's regions as its children, the
//! hex view's pages with unit data masked until revealed, a deep link through an installer's graph, an export.
//! `core.rs` drives the core over the same backend.

#![cfg(all(feature = "engine", not(target_arch = "wasm32")))]

mod support;

use std::time::{Duration, Instant};

use ngfxe_fw_proto::die::RegionKind;
use ngfxe_fw_proto::studio::JobState;
use ngfxe_fw_proto::{RootSpec, VerdictDto};
use ngfxe_fw_studio::backend::local::LocalBackend;
use ngfxe_fw_studio::model::explorer::{Dest, Explorer, RowKey, Sel};
use ngfxe_fw_studio::model::hexpages::Byte;
use ngfxe_fw_studio::model::paths::DeepLink;

fn explorer() -> Explorer {
    Explorer::new(Box::new(
        LocalBackend::with_opener(Box::new(support::Files::standard()), None).unwrap(),
    ))
}

/// Polls until nothing is in flight for a few rounds.
fn settle(e: &mut Explorer) {
    let t = Instant::now();
    let mut quiet = 0;
    while quiet < 3 {
        e.poll();
        if e.idle() {
            quiet += 1;
        } else {
            quiet = 0;
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(t.elapsed() < Duration::from_secs(120), "the explorer did not settle");
    }
}

fn labels(e: &Explorer) -> Vec<String> {
    (0..e.rows().len()).map(|i| e.row_view(i).label).collect()
}

#[test]
fn a_synthetic_die_opens_to_its_regions_and_its_checks() {
    let mut e = explorer();
    e.open(RootSpec::HostPath {
        path: "synthetic.nor".into(),
    });
    settle(&mut e);
    assert_eq!(e.roots(), ["synthetic.nor"]);
    let l = labels(&e);
    assert_eq!(l[0], "synthetic.nor");
    for want in [
        "MCU",
        "hole",
        "PPM window",
        "PMM category 2",
        "PMM category 1",
        "PMM category 0",
    ] {
        assert!(l.iter().any(|x| x == want), "{want} in {l:?}");
    }
    assert!(e.row_view(0).expanded && e.row_view(0).expandable);
    let d = e.die("synthetic.nor").expect("a die map");
    assert_eq!(d.kind, "die");
    assert!(d.checks.iter().all(|c| c.verdict != VerdictDto::Fail), "{:?}", d.checks);
    // the root was selected on open, and identified as the CLI identifies it
    assert_eq!(e.selection(), Some(&Sel::Node("synthetic.nor".into())));
    let id = e.node("synthetic.nor").unwrap().identify.done().expect("identified");
    assert_eq!(id.size, Some(16 << 20));
    assert!(id.mcu.as_ref().is_some_and(|m| m.e1.ident.starts_with("OK|")));
    // open → tree shown was measured
    assert_eq!(e.timings.len(), 1);
    assert!(e.timings[0].open_to_tree_ms >= 0.0);
}

#[test]
fn the_hex_view_reads_pages_and_masks_unit_data_until_revealed() {
    let mut e = explorer();
    e.open(RootSpec::HostPath {
        path: "synthetic.nor".into(),
    });
    settle(&mut e);
    let die = support::die();
    // the PMM's first category region, as a region selection
    let (row, k) = e
        .rows()
        .iter()
        .enumerate()
        .find_map(|(i, r)| match r {
            RowKey::Region(_, k, _) if e.die("synthetic.nor").unwrap().regions[*k].kind == RegionKind::Pmm => {
                Some((i, *k))
            }
            _ => None,
        })
        .unwrap();
    e.select_row(row);
    let region = e.die("synthetic.nor").unwrap().regions[k].clone();
    let t = e.hex.target().unwrap().clone();
    assert_eq!(
        (t.start, t.len, t.address),
        (region.range.start, region.range.len(), u64::from(region.address))
    );
    e.want_bytes(0..0x2000);
    settle(&mut e);
    let mut masked = 0;
    for off in 0..0x2000u64 {
        match e.hex.byte(off) {
            Byte::Data(b) => assert_eq!(b, die[(t.start + off) as usize], "at 0x{off:X}"),
            Byte::Masked => masked += 1,
            other => panic!("0x{off:X}: {other:?}"),
        }
    }
    assert!(masked > 0, "the PMM's record data are masked");
    // revealed: every byte as the die holds it
    e.set_reveal("synthetic.nor", true);
    assert!(e.hex.target().unwrap().reveal);
    e.want_bytes(0..0x2000);
    settle(&mut e);
    for off in 0..0x2000u64 {
        assert_eq!(
            e.hex.byte(off),
            Byte::Data(die[(t.start + off) as usize]),
            "revealed at 0x{off:X}"
        );
    }
}

#[test]
fn a_deep_link_walks_an_installers_graph_to_its_node() {
    let mut e = explorer();
    e.open_link(DeepLink::parse("synthetic.exe#!/@overlay!/Disk1/@is/mcu.bin"));
    settle(&mut e);
    let target = "synthetic.exe!/@overlay!/Disk1/@is/mcu.bin";
    assert_eq!(e.selection(), Some(&Sel::Node(target.into())), "{:?}", labels(&e));
    let l = labels(&e);
    for want in [
        "synthetic.exe",
        "@overlay",
        "Disk1",
        "@is",
        "mcu.bin",
        "lang.ppm",
        "readme.txt",
    ] {
        assert!(l.iter().any(|x| x == want), "{want} in {l:?}");
    }
    // an MCU image alone: identified, mapped as an MCU image
    settle(&mut e);
    let n = e.node(target).unwrap();
    assert!(n.identify.done().is_some_and(|i| i.mcu.is_some()));
    assert_eq!(e.die(target).map(|d| d.kind.as_str()), Some("mcu-image"));
    // the window's container interpreted as the engine says
    let ppm = e.node("synthetic.exe!/@overlay!/Disk1/@is/lang.ppm");
    assert!(ppm.is_some());
}

#[test]
fn an_export_is_a_job_that_masks_unless_revealed() {
    let mut e = explorer();
    e.open(RootSpec::HostPath {
        path: "synthetic.nor".into(),
    });
    settle(&mut e);
    let die = support::die();
    let id = e.export(Dest::File("masked.nor".into()), false).unwrap();
    settle(&mut e);
    let f = e.take_finished();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].id, id);
    assert_eq!(f[0].bytes.len(), die.len());
    assert!(f[0].masked > 0 && f[0].bytes != die, "unit data masked in the file");
    e.saved(id, Ok("written".into()));
    assert!(matches!(&e.jobs[0].state, JobState::Done { text, written: true } if text == "written"));
    // revealed, and the second confirmation given: the die as it is
    e.set_reveal("synthetic.nor", true);
    let id = e.export(Dest::File("open.nor".into()), true).unwrap();
    settle(&mut e);
    let f = e.take_finished();
    assert_eq!(f[0].id, id);
    assert_eq!(f[0].masked, 0);
    assert!(f[0].bytes == die, "the revealed export is the die");
    assert_eq!(f[0].sha256, ngfxe_digest::Hex(&ngfxe_digest::sha256(&die)).to_string());
    // a region exports as its range
    let k = e
        .die("synthetic.nor")
        .unwrap()
        .regions
        .iter()
        .position(|r| r.kind == RegionKind::Ppm)
        .unwrap();
    let r = e.die("synthetic.nor").unwrap().regions[k].range;
    e.select(Sel::Region("synthetic.nor".into(), k));
    let _ = e.export(Dest::File("win.bin".into()), false).unwrap();
    settle(&mut e);
    let f = e.take_finished();
    assert!(f[0].bytes == die[r.start as usize..r.end as usize]);
    assert!(
        f[0].name.ends_with(&format!("{:08x}-{:08x}.bin", r.start, r.end)),
        "{}",
        f[0].name
    );
}
