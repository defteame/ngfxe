// SPDX-License-Identifier: MPL-2.0

//! TIKU's two DSP programs and the chip's tables, read from the 6230's packages (`RH-12`) by `ngfxe-fw-mcu::tiku` and
//! `ngfxe-fw-analyze::c55x::tiku`. Firmware trials, skipped without `NGFXE_FIRMWARES`, on 03.14 (the oldest), 04.44
//! (the last of the first software line) and 05.50 (the line approved first), each MCU container found through its
//! installer in the library's zip (the solid `.dpc` too, on 05.50):
//!
//! - the programs: the A-DSP's at `0x800000`, the C-DSP's five pages up, their ends;
//! - the hand-over: the reset targets inside the boot blocks the MCU copies;
//! - the loaders: the A-DSP's section rows, each verified against its XOR-16, and the bytes each copy site loads; the
//!   C-DSP bytes no piece claims are a dense, uniform fill between the pieces;
//! - the dense data: the dense windows (above 7 bits a byte in 256-byte windows), every run of sixteen or more
//!   untouched, and the A-DSP's two audio streams (MPEG-1 layer III, AAC in ADTS);
//! - the chip's tables, each by its count and digest ([`digest`]);
//! - identify: the image named by its identity block (`RH12_28_-`, its version, `RH-12` and `RH-28`), its window, its
//!   entry word `0x200` and its two programs.
//!
//! No firmware byte is kept.

use ngfxe_fw_analyze::audio::StreamKind;
use ngfxe_fw_analyze::c55x::tiku::analyse_image;
use ngfxe_fw_facade::identify::tiku_facts;
use ngfxe_fw_mcu::regions;
use ngfxe_fw_mcu::tiku::chip;
use ngfxe_fw_mcu::tiku::dsp::load::Limits;
use ngfxe_fw_mcu::tiku::dsp::{self, Claim, Slot, Window};
use ngfxe_fw_mcu::tiku::ueme::Access;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_testkit::{Corpus, Root};
use ngfxe_tests::fail;
use ngfxe_tests::tiku::{self, Package, V03_14, V04_44, V05_50, ZIP};

/// One build: its package and what it shows.
struct Build {
    package: Package,
    /// The C-DSP program's end.
    c_end: u32,
    /// Dense windows: (A-DSP, C-DSP).
    dense: (u32, u32),
    /// Loads: (A-DSP, C-DSP).
    loads: (usize, usize),
    /// The C-DSP's unclaimed runs of 256 B or more.
    c_gaps: &'static [(u32, u32)],
    /// The A-DSP's audio streams' starts: (MPEG audio, ADTS).
    streams: (u32, u32),
    /// Timers, pads.
    chip: (usize, usize),
    /// The tables' counts and digests: timers, pads, region rows, slots, flash parts.
    digests: [(usize, &'static str); 5],
}

/// The tables every build holds alike: blocks, banks, sources, pins.
const SAME: [(usize, &str); 4] = [
    (49, "adf4677a18b1f425"),
    (21, "9442806012895d8c"),
    (217, "912d1f00d0219446"),
    (110, "1565fe4a037afb6f"),
];

const BUILDS: [Build; 3] = [
    Build {
        package: V05_50,
        c_end: 0x0090_0000,
        dense: (378, 464),
        loads: (206, 297),
        c_gaps: &[
            (0x008B_18DE, 0x008C_00C0),
            (0x008D_5084, 0x008E_00C0),
            (0x008F_CC7E, 0x0090_0000),
        ],
        streams: (0x0088_6F00, 0x0088_A280),
        chip: (6, 24),
        digests: [
            (6, "2a5c21cd203dabb8"),
            (24, "cd21ad37f4ed7a12"),
            (52, "f013197991546c5c"),
            (58, "63de68b6764bfa09"),
            (10, "e70ced3bdc024540"),
        ],
    },
    Build {
        package: V04_44,
        c_end: 0x0090_0000,
        dense: (401, 480),
        loads: (199, 286),
        c_gaps: &[
            (0x008B_0B10, 0x008C_00C0),
            (0x008D_4096, 0x008E_00C0),
            (0x008F_D86E, 0x0090_0000),
        ],
        streams: (0x0088_5000, 0x0088_8380),
        chip: (7, 21),
        digests: [
            (7, "65b02a1dd9a3c777"),
            (21, "9474a2261d1f05c2"),
            (57, "20f8429173cbf8d1"),
            (55, "1e62fa0e2343cdf7"),
            (8, "35e35f388c2b2046"),
        ],
    },
    Build {
        package: V03_14,
        c_end: 0x008F_D81C,
        dense: (400, 441),
        loads: (204, 286),
        c_gaps: &[(0x008B_0B0C, 0x008C_00C0), (0x008D_4092, 0x008E_00C0)],
        streams: (0x0088_5000, 0x0088_8380),
        chip: (7, 21),
        digests: [
            (7, "648809f80e9a13e1"),
            (21, "f2e3fae5bfae8309"),
            (57, "20f8429173cbf8d1"),
            (55, "1e62fa0e2343cdf7"),
            (8, "35e35f388c2b2046"),
        ],
    },
];

/// The count of `lines` and the first 16 hex digits of the SHA-256 of their newline-ended text.
fn digest(lines: &[String]) -> (usize, String) {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    (lines.len(), ngfxe_tests::sha16(text))
}

/// A PLL pair as one field: `multiplier << 8 | divider`.
fn pair(p: Option<[u8; 2]>) -> u32 {
    p.map_or(0, |[m, d]| u32::from(m) << 8 | u32::from(d))
}

/// Every table's count and digest: blocks, banks, sources, pins, then timers, pads, region rows, slots, flash parts.
fn table_digests(t: &chip::ChipTables) -> Result<Vec<(usize, String)>, Failed> {
    let none = |what: &str| fail(format!("no {what}"));
    let blocks = t.blocks.as_ref().ok_or_else(|| none("block table"))?;
    let irq = t.interrupts.as_ref().ok_or_else(|| none("interrupt tables"))?;
    let timers = t.timers.as_ref().ok_or_else(|| none("timer table"))?;
    let pads = t.pads.as_ref().ok_or_else(|| none("pad table"))?;
    let rt = t.regions.as_ref().ok_or_else(|| none("region table"))?;
    let pins = t.pins.as_ref().ok_or_else(|| none("pin table"))?;
    let slots = t.ueme.as_ref().ok_or_else(|| none("slot table"))?;
    let parts = t.flash.as_ref().ok_or_else(|| none("flash-part table"))?;
    Ok(vec![
        digest(
            &blocks
                .blocks
                .iter()
                .map(|r| format!("{:08x}\t{:08x}\t{:08x}", r.base, r.extent, r.kind))
                .collect::<Vec<_>>(),
        ),
        digest(
            &irq.banks
                .iter()
                .map(|r| format!("{:08x}\t{:08x}\t{:08x}", r.pending, r.mask_a, r.mask_b))
                .collect::<Vec<_>>(),
        ),
        digest(
            &irq.sources
                .iter()
                .map(|r| format!("{:02x}\t{:02x}", r.bank, r.bit))
                .collect::<Vec<_>>(),
        ),
        digest(
            &pins
                .pins
                .iter()
                .map(|r| {
                    let first = pins.ports[usize::from(r.port)].registers[0];
                    format!("{first:08x}\t{:02x}\t{:02x}\t{:04x}", r.line, r.bit, r.flags)
                })
                .collect::<Vec<_>>(),
        ),
        digest(
            &timers
                .timers
                .iter()
                .map(|r| {
                    format!(
                        "{:08x}\t{:08x}\t{:02x}\t{:08x}",
                        r.number,
                        r.base,
                        r.width(),
                        r.clock_milli()
                    )
                })
                .collect::<Vec<_>>(),
        ),
        digest(
            &pads
                .pads
                .iter()
                .map(|r| format!("{:08x}\t{:04x}", r.register, r.value))
                .collect::<Vec<_>>(),
        ),
        digest(
            &regions::device_rows(&rt.empty, 0x0800_0000)
                .iter()
                .map(|r| format!("{r:08x}"))
                .collect::<Vec<_>>(),
        ),
        digest(
            &slots
                .slots
                .iter()
                .map(|s| {
                    format!(
                        "{:02x}\t{:x}\t{:02x}\t{:02x}\t{:x}\t{:02x}",
                        s.slot,
                        s.device,
                        s.address,
                        s.bits,
                        Access::code(s.access),
                        s.shadow
                    )
                })
                .collect::<Vec<_>>(),
        ),
        digest(
            &parts
                .parts
                .iter()
                .map(|p| {
                    format!(
                        "{:04x}\t{:04x}\t{:04x}\t{:08x}\t{:04x}\t{:04x}\t{:02x}",
                        p.maker,
                        p.device,
                        p.ext,
                        p.flash_word,
                        pair(p.mcu_pll),
                        pair(Some(p.dsp_pll)),
                        p.sti & 0x3F
                    )
                })
                .collect::<Vec<_>>(),
        ),
    ])
}

fn build(fw: &Corpus, b: &Build, c: &mut Checks) -> Result<(), Failed> {
    let v = b.package.version;
    let (img, _) = tiku::decrypted(fw, &b.package)?;
    let w = Window::of(&img);
    // the programs
    let p = dsp::programs(&img);
    c.eq(&format!("{v}: two programs"), p.len(), 2)?;
    let (a, cd) = (p[0], p[1]);
    c.eq(
        &format!("{v}: the A-DSP's"),
        (a.slot, a.start, a.end),
        (Slot::Adsp, 0x0080_0000, 0x008A_0000),
    )?;
    c.eq(
        &format!("{v}: the C-DSP's"),
        (cd.slot, cd.start, cd.end),
        (Slot::Cdsp, 0x008A_0000, b.c_end),
    )?;
    // the hand-over
    let ha = dsp::handover(&w, &a).map_err(fail)?;
    let hc = dsp::handover(&w, &cd).map_err(fail)?;
    c.eq(
        &format!("{v}: the A-DSP's reset"),
        (ha.reset, ha.boot_at),
        (0x0080_0131, 0x0080_0206),
    )?;
    c.eq(
        &format!("{v}: the C-DSP's reset"),
        (hc.reset, hc.boot_at, hc.page),
        (0x0080_00C0, 0x008C_00CA, 5),
    )?;
    // the A-DSP's section table, every row verified
    let t = dsp::checked_sections(&w, &a, dsp::ADSP_SECTION_TABLE).ok_or_else(|| fail("no section table"))?;
    c.eq(&format!("{v}: section rows"), t.len(), 6)?;
    c.ok(&format!("{v}: every row's XOR-16 holds"), t.iter().all(|s| s.verified))?;
    // the analysis
    let all = analyse_image(&img, &Limits::DEFAULT);
    let ra = all[0].1.as_ref().map_err(fail)?;
    let rc = all[1].1.as_ref().map_err(fail)?;
    c.eq(
        &format!("{v}: loads"),
        (ra.walk.loads.len(), rc.walk.loads.len()),
        b.loads,
    )?;
    c.eq(&format!("{v}: dense windows"), (ra.windows.1, rc.windows.1), b.dense)?;
    // every copied A-DSP section is a load the walk made
    for s in t.iter().filter(|s| s.flags & 1 == 1) {
        c.ok(
            &format!("{v}: the section at {:#x} is loaded", s.flash),
            ra.walk
                .loads
                .iter()
                .any(|l| l.flash() == Some(s.flash) && l.dst_program() == s.dst),
        )?;
    }
    // the C-DSP: what nothing claims is the fill between the pieces
    let gaps: Vec<(u32, u32)> = rc
        .map
        .iter()
        .filter(|r| r.claim == Claim::Unclaimed && r.len() >= 0x100)
        .map(|r| (r.start, r.end))
        .collect();
    c.eq(&format!("{v}: the C-DSP's unclaimed runs"), gaps.as_slice(), b.c_gaps)?;
    // every long dense run untouched except in its edge windows (a load or a reached instruction may end or start in
    // one); uniform except the one holding the A-DSP's audio
    for r in [ra, rc] {
        for d in r.dense.iter().filter(|d| d.windows >= 16) {
            let audio = r.streams.iter().any(|s| s.start < d.end && d.start < s.end);
            c.ok(
                &format!("{v}: the dense run at {:#x} is untouched", d.start),
                d.claimed + d.reached <= 2 * 256,
            )?;
            c.eq(
                &format!("{v}: the dense run at {:#x} is uniform", d.start),
                d.uniform(),
                Some(!audio),
            )?;
        }
    }
    c.eq(&format!("{v}: the C-DSP's streams"), rc.streams.len(), 0)?;
    let s = &ra.streams;
    c.eq(&format!("{v}: the A-DSP's streams"), s.len(), 2)?;
    c.eq(
        &format!("{v}: the MPEG audio"),
        (s[0].kind, s[0].start, s[0].frames, s[0].rate, s[0].kbps),
        (StreamKind::Mpeg { version: 1, layer: 3 }, b.streams.0, 42, 44_100, 96),
    )?;
    c.eq(
        &format!("{v}: the ADTS"),
        (s[1].kind, s[1].start, s[1].frames, s[1].rate),
        (StreamKind::Adts, b.streams.1, 32, 32_000),
    )?;
    // the chip's tables
    let ct = chip::tables(&img);
    let blocks = ct.blocks.ok_or_else(|| fail("no block table"))?;
    c.eq(&format!("{v}: blocks"), blocks.blocks.len(), 49)?;
    let irq = ct.interrupts.ok_or_else(|| fail("no interrupt tables"))?;
    c.eq(
        &format!("{v}: interrupt banks, sources"),
        (irq.banks.len(), irq.sources.len()),
        (21, 217),
    )?;
    let timers = ct.timers.ok_or_else(|| fail("no timer table"))?;
    let pads = ct.pads.ok_or_else(|| fail("no pad table"))?;
    c.eq(
        &format!("{v}: timers, pads"),
        (timers.timers.len(), pads.pads.len()),
        b.chip,
    )?;
    let clocks: Vec<u32> = timers.timers.iter().map(chip::Timer::clock_milli).collect();
    c.ok(
        &format!("{v}: the timers' clocks"),
        clocks.iter().all(|k| *k == 20_583 || *k == 32_768),
    )?;
    tables_and_identity(&img, b, c)
}

/// Every table by its count and digest; what identify says of the image.
fn tables_and_identity(img: &[u8], b: &Build, c: &mut Checks) -> Result<(), Failed> {
    let v = b.package.version;
    let got = table_digests(&chip::tables(img))?;
    let want: Vec<(usize, String)> = SAME
        .iter()
        .chain(b.digests.iter())
        .map(|(n, d)| (*n, (*d).to_owned()))
        .collect();
    let names = [
        "blocks",
        "banks",
        "sources",
        "pins",
        "timers",
        "pads",
        "region rows",
        "slots",
        "flash parts",
    ];
    for ((name, g), w) in names.iter().zip(&got).zip(&want) {
        c.eq(&format!("{v}: the {name}' count and digest"), g, w)?;
    }
    // identify: the image named, its header's facts and its two programs
    let f = tiku_facts(img).ok_or_else(|| fail("identify gives no TIKU facts"))?;
    c.eq(
        &format!("{v}: identify's identity"),
        (f.version.as_deref(), f.product.as_deref(), f.designators.as_slice()),
        (
            Some(v),
            Some("RH12_28_-"),
            &["RH-12".to_owned(), "RH-28".to_owned()][..],
        ),
    )?;
    c.eq(
        &format!("{v}: identify's entry and window start"),
        (f.entry.as_deref(), f.window.as_ref().map(|w| w[0].as_str())),
        (Some("0x00000200"), Some("0x00000200")),
    )?;
    let progs: Vec<(&str, &str, &str)> = f
        .programs
        .iter()
        .map(|p| (p.slot.as_str(), p.start.as_str(), p.end.as_str()))
        .collect();
    let c_end = format!("0x{:08X}", b.c_end);
    c.eq(
        &format!("{v}: identify's programs"),
        progs,
        vec![
            ("adsp", "0x00800000", "0x008A0000"),
            ("cdsp", "0x008A0000", c_end.as_str()),
        ],
    )?;
    Ok(())
}

fn main() {
    let trials = BUILDS
        .iter()
        .map(|b| {
            trial::root_trial(
                &format!(
                    "tiku: the 6230's {} DSP programs and chip tables read",
                    b.package.version
                ),
                Root::Firmwares,
                &[ZIP],
                move |fw, c| build(fw, b, c),
            )
        })
        .collect();
    trial::run(trials);
}
