// SPDX-License-Identifier: MPL-2.0

//! The scratch blocks (`ngfxe_node_upp::scratch`): every SoC block the node does not model is store-and-return,
//! counted and loud, with a section and an end-of-run census (the `upp8m:` report line).
//!
//! The HLE-mode pin digests a fixed script's transcript and the block's saved bytes. A digest that moves on purpose is
//! a golden move, never a re-pin in passing.

#![allow(
    clippy::print_stderr,
    clippy::disallowed_macros,
    reason = "the digest is printed for a deliberate re-pin"
)]

mod support;

use core::fmt::Write as _;

use ngfxe_device_bench::Bench;
use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{Diag, ResetKind, Stream};
use ngfxe_emu_state::{load, save};
use ngfxe_ip_upp::clock::MASTER_PER_TICK;
use ngfxe_node_upp::board::BoardFacts;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::scratch::{self, Scratch, ScratchSection};
use support::{facts, node_from};

/// The UPP's blocks that are scratch in HLE mode, in the node's order (TESTIF only without the self-test wiring).
const SCRATCH_BLOCKS: [(&str, u32, u32); 9] = [
    ("RHEA", 0x0600_0000, 0x00E),
    ("TESTIF", 0x0600_F000, 0x014),
    ("CODER", 0x0601_0300, 0x00C),
    ("SCU", 0x0601_0600, 0x016),
    ("RxM", 0x0601_0700, 0x016),
    ("MFI", 0x0601_0900, 0x05C),
    ("BIF", 0x0601_0A00, 0x002),
    ("GPRSCIP", 0x0601_0B00, 0x012),
    ("CDMA", 0x0601_1000, 0xC20),
];

/// The blocks as the node builds them on a board with the self-test wiring (no TESTIF).
fn blocks() -> Vec<Scratch> {
    SCRATCH_BLOCKS
        .iter()
        .filter(|b| b.0 != "TESTIF")
        .map(|&(n, base, size)| Scratch::new(n, base, size))
        .collect()
}

/// The stderr lines since the last call.
fn stderr_lines(f: &mut Bench) -> Vec<String> {
    let mut v = Vec::new();
    f.cx.fx.drain_diags(|d| {
        if let Diag::Line {
            stream: Stream::Stderr,
            text,
        } = d
        {
            v.push(text);
        }
    });
    v
}

/// The node builds these scratch blocks in order: eight with the self-test wiring, plus TESTIF without it.
#[test]
fn the_scratch_blocks_are_the_recorded_ones() {
    let bf = facts("rh20-0901");
    let shape = |bf: &BoardFacts| -> Vec<(&'static str, u32, u32)> {
        let n = node_from(bf, &UppOptions::default(), 0x0100_0100);
        n.fab()
            .devs()
            .scratch()
            .iter()
            .map(|s| (s.name, s.base, s.size))
            .collect()
    };
    let wired = shape(&bf);
    let want: Vec<(&str, u32, u32)> = SCRATCH_BLOCKS.iter().copied().filter(|b| b.0 != "TESTIF").collect();
    assert_eq!(wired, want);
    assert_eq!(wired.len(), 8);
    let unwired = shape(&BoardFacts { wiring: None, ..bf });
    assert_eq!(unwired, SCRATCH_BLOCKS);
    for n in ["EBUSC", "LEAD3MMI", "DSPMIF"] {
        assert!(!unwired.iter().any(|b| b.0 == n), "{n} is a model");
    }
    assert_eq!(scratch::UPP_BLOCKS, 22);
}

/// A scratch block records its first access with its pc, announces it once on stderr, counts every access and the
/// range touched, and stays store-and-return.
#[test]
fn a_scratch_block_is_loud_and_counted() {
    let mut u = blocks();
    let i = u.iter().position(|s| s.name == "CODER").unwrap();
    let mut f = Bench::new("scratch").ticks(MASTER_PER_TICK);
    f.pc = 0x0123_4568;
    assert!(!u[i].any);
    let _ = f.rd16(&mut u[i], 0x004);
    f.wr16(&mut u[i], 0x008, 0xBEEF);
    let _ = f.rd16(&mut u[i], 0x002);
    let c = &u[i];
    assert!(c.any);
    assert_eq!(c.first_pc, 0x0123_4568);
    assert_eq!(c.first_off, 0x004);
    assert!(!c.first_is_write);
    assert_eq!(c.reads, 2);
    assert_eq!(c.writes, 1);
    assert_eq!(c.touched_lo, 0x002);
    assert_eq!(c.touched_hi, 0x008);
    assert_eq!(f.rd16(&mut u[i], 0x008), 0xBEEF);
    assert_eq!(
        stderr_lines(&mut f),
        [
            "SCRATCH  CODER+0x004 read at pc=0x01234568: first access to an UNMODELLED block (store-and-return; \
          known limitation `ngfxe-node-upp::scratch (8 blocks)`).  This is a finding."
        ]
    );
    let mut s = String::new();
    scratch::write_census(&mut s, scratch::UPP_BLOCKS, &u).unwrap();
    assert_eq!(
        s,
        "upp8m: 22 block(s), 14 modelled, 8 scratch; 4 scratch access(es) in 1 block(s)\n  CODER     0x06010300  \
         r=3      w=1       offsets 0x002..0x008  first R +0x004 pc=0x01234568\n  untouched: RHEA SCU RxM MFI BIF GPRSCIP \
         CDMA\n"
    );
    // the UPP reset: the store forgets, the counters and the first access stay
    u[i].reset(ResetKind::Purx, &mut f.cx);
    assert_eq!(f.rd16(&mut u[i], 0x008), 0);
    assert_eq!(u[i].writes, 1);
    assert!(stderr_lines(&mut f).is_empty(), "announced once");
}

/// The node's report prints the module's census of the node's blocks.
#[test]
fn the_nodes_report_is_the_census() {
    let n = node_from(&facts("rh20-0901"), &UppOptions::default(), 0x0100_0100);
    let (mut census, mut report) = (String::new(), String::new());
    scratch::write_census(&mut census, scratch::UPP_BLOCKS, n.fab().devs().scratch()).unwrap();
    n.write_scratch_census(&mut report).unwrap();
    assert_eq!(report, census);
    assert_eq!(
        census,
        "upp8m: 22 block(s), 14 modelled, 8 scratch; 0 scratch access(es) in 0 block(s)\n  untouched: RHEA CODER SCU \
         RxM MFI BIF GPRSCIP CDMA\n"
    );
    let mut whole = String::new();
    n.write_chipset_report(&mut whole).unwrap();
    assert!(
        whole.ends_with(&census),
        "the chipset's report ends with it in HLE mode"
    );
}

/// The section holds every block's whole store and counters and round-trips into a twin. The model declares the leaf;
/// the node names the section (`upp.scratch` on a one-node board).
#[test]
fn the_section_round_trips() {
    let (mut a, mut b) = (blocks(), blocks());
    let mut f = Bench::new("scratch").ticks(MASTER_PER_TICK);
    f.pc = 0x0123_4568;
    f.wr16(&mut a[1], 0x008, 0xBEEF); // CODER
    let leaf = scratch::SECTION;
    assert_eq!(
        (leaf.name, leaf.sub, leaf.version),
        ("scratch", "", scratch::STATE_VERSION)
    );
    let bytes = save(leaf.name, &mut ScratchSection(&mut a)).unwrap();
    load(leaf.name, &mut ScratchSection(&mut b), &bytes).unwrap();
    assert_eq!(save(leaf.name, &mut ScratchSection(&mut b)).unwrap(), bytes);
    assert_eq!(bytes.len(), 8 * (8 + 8 + 0xC20 + 8 + 8 + 4 + 4 + 1 + 4 + 4 + 1));
    assert_eq!(a, b);
    assert_eq!(f.rd16(&mut b[1], 0x008), 0xBEEF);
    let n = node_from(&facts("rh20-0901"), &UppOptions::default(), 0x0100_0100);
    use ngfxe_emu_core::Node as _;
    let decl = n
        .sections()
        .iter()
        .find(|d| d.parts.leaf == "scratch")
        .copied()
        .unwrap();
    assert_eq!(
        (decl.name.as_str(), decl.version, decl.owner),
        ("upp.scratch", 2, leaf.owner)
    );
    assert_eq!(leaf.owner, "ngfxe_node_upp::scratch");
}

// --- the HLE-mode behaviour pin ------------------------------------------------------------------------------------

/// Appends the bench's news since the last call: its lines, the fabric's commands and the context's counters.
fn news(f: &mut Bench, t: &mut String) {
    for l in f.lines() {
        let _ = writeln!(t, "line {l}");
    }
    for c in f.fab.log.drain(..) {
        let _ = writeln!(t, "fab {c:?}");
    }
    let _ = writeln!(t, "counters {:?}", f.cx.fx.counters_mut());
}

/// Appends the length and digest of `d`'s section bytes.
fn section<T: ngfxe_emu_state::Visit + ?Sized>(what: &str, d: &mut T, t: &mut String) {
    let b = save(what, d).unwrap_or_else(|e| panic!("{what}: {e:?}"));
    let _ = writeln!(t, "section {what} {} {:016X}", b.len(), fnv1a64_of(&b));
}

fn scratch_script() -> String {
    let mut t = String::new();
    let mut f = Bench::new("hle-pins").ticks(MASTER_PER_TICK);
    f.pc = 0x0100_0000;
    let mut s = Scratch::new("CODER", 0x0601_0300, 0x00C);
    for off in (0..0x10).step_by(2) {
        f.wr16(&mut s, off, 0x3000 | off);
    }
    for off in (0..0x10).step_by(2) {
        let v = f.rd16(&mut s, off);
        let _ = writeln!(t, "rd {off:X} {v:X}");
    }
    news(&mut f, &mut t);
    section("scratch", &mut s, &mut t);
    Device::reset(&mut s, ResetKind::PowerOn, &mut f.cx);
    section("scratch", &mut s, &mut t);
    t
}

/// The scratch store standing in for CODER, SCU, RxM, MFI, RHEA and the `0x06011000` block in HLE mode keeps its
/// pinned transcript and bytes.
#[test]
fn hle_mode_behaviour_is_pinned() {
    let now = fnv1a64_of(scratch_script().as_bytes());
    eprintln!("behaviour scratch: 0x{now:016X}");
    assert_eq!(
        now, 0x1401_F224_032D_4019,
        "HLE mode moved: behaviour scratch, now 0x{now:016X}"
    );
}
