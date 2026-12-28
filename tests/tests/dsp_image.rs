// SPDX-License-Identifier: MPL-2.0

//! The DSP image and its tooling on the tested builds' dies, reconciled with an earlier analysis (not a replay):
//!
//! - Facts: the DSP region, the 32 vector records and each vector's class from its target's code (v25–v27 included),
//!   the reset handler's copy table, zero-fill and paint tables, the C runtime's initialisation records, `IVPD`/`IVPH`
//!   and `main`, all read by walking the handler (`ngfxe-fw-mcu::dsp`); checked against the build's row (`DspFacts`)
//!   where it has numbers and against the golden everywhere.
//! - Descent: the Lead3 descent (`ngfxe-fw-analyze::c55x`) reaches at least as far as the earlier analysis, with no
//!   branch target inside another instruction, no two decodes sharing a byte, and every stop at a head SPRU374G leaves
//!   unassigned or at a listed delta.
//! - Reconcile (04.08 and 06.34): an earlier descent from 2024 with radare2, reproduced site for site from this crate's
//!   decoder with its decoder's five behaviours and its classifier's rules ([`earlier_with`], `Rules::EARLIER`): 34,819
//!   instructions, 112,871 bytes (06.34: 34,831), 19 stops. Then each difference is undone in turn (the
//!   compare-and-branch followed, +318, +2 stops; no fall-through after `RESET`, −52; `0xB9` unassigned, −2: the
//!   reading recorded at the time, 35,083 and 21; the `0xEB` row; the 27 guessed lengths, Δ 0), then the further ones
//!   (the `k23` lengths, the qualifiers, the pairs), then the soft-dual packets (the heads `0x8A`–`0x8F` decoded,
//!   `L3-SD-FAMILY`: on 04.08 +387 instructions, −19 stops), ending at the Lead3 descent. Every step's numbers are in
//!   the golden.
//! - Census: every port the earlier census found in its reached code is found too, and each further one is among those
//!   of its linear sweep (04.08 and 06.34: `tests/golden/lle/dsp-image-earlier-ports.tsv`); the join with the MCU's
//!   block map (`o = 2p`); the MMRs `0x2C`/`0x2D`/`0x37`/`0x5C` with their uses; the status registers by bit (`INTM` at
//!   `ST1_55` bit 10, bit 11 never touched); the vectors' CTSI table; the MDI's rings and cursors and the roots that
//!   reach the first RET write, d2m post and m2d read.
//! - The join (no die): a few of the earlier census's ports joined to their blocks and offsets by `o = 2p`.
//! - The decode differential over the firmware (a trial, so it never passes without a die): at every instruction start
//!   of the build's reached code and of its linear sweep (the sets `cargo xtask dsp r2-compare` compares with radare2),
//!   the core's decoder (`ngfxe-isa-c55x`, through [`CoreUnderTest`]) and the reference's agree under the Lead3's page
//!   model: the row, the length and the raw fields, or the same kind of refusal.
//! - The mailbox: on every tested UPP build's die the MCU's own descriptor (`ngfxe-fw-mcu::dsp::mailbox`) names the
//!   layout the build's row records.
//!
//! The golden (`tests/golden/lle/dsp-image-census.tsv`) is hash-only: addresses, lengths, counts, and SHA-256 prefixes
//! of each measurement's canonical text. `NGFXE_TRIAL_RECORD` re-records it. An absent die (`ngfxe factory`'s, in
//! `NGFXE_CACHE`) is a loud skip.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ngfxe_c55x_kit::CoreUnderTest;
use ngfxe_c55x_ref::diff::{C55xUnderTest, RefUnderTest};
use ngfxe_c55x_ref::model::Config;
use ngfxe_c55x_ref::shared::{PageModel, RawDecode};

use ngfxe_fw_analyze::c55x::calls::Root;
use ngfxe_fw_analyze::c55x::census::{block_of, mcu_of_port};
use ngfxe_fw_analyze::c55x::coverage::{BlockClass, linear};
use ngfxe_fw_analyze::c55x::{
    DspReport, MdiReport, Options, Reach, Rules, StatusCensus, descend, descend_with_tables, report,
};
use ngfxe_fw_mcu::DCT4_LINK_BASE;
use ngfxe_fw_mcu::dsp::{
    DspImage, Flash, Mailbox, Program, VectorClass, dsp_image, flash_of_program, flash_of_word, mailbox,
};
use ngfxe_isa_c55x::decode::{Form, Insn, Rows, Unknown, decode, decode_with};
use ngfxe_isa_c55x::table::{Cite, ROWS};
use ngfxe_testkit::golden;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::builds::upp::DspFacts;
use ngfxe_tests::fail;
use ngfxe_tests::lead3::stop_key;
use ngfxe_tests::read_image;
use ngfxe_tests::sha16;

const GOLDEN: &str = include_str!("../golden/lle/dsp-image-census.tsv");
const RECORD: &str = "dsp-image-census.tsv";
/// The earlier analysis's port census: per build it ran on, the ports of its reached code and of its linear sweep.
const EARLIER_PORTS: &str = include_str!("../golden/lle/dsp-image-earlier-ports.tsv");

/// The tested `upp` builds whose DSP program runs on the emulated Lead3 and whose row carries the measured numbers.
fn builds() -> Vec<&'static str> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .upp_where(|f| f.dsp_image.is_some())
        .ids()
}

/// The heads SPRU374G Table 6-1 leaves unassigned.
const UNASSIGNED: [u8; 19] = [
    0x0A, 0x0B, 0x6B, 0x88, 0x89, 0x8A, 0x8B, 0x8C, 0x8D, 0x8E, 0x8F, 0x93, 0x97, 0x9B, 0xB9, 0xBA, 0xFD, 0xFE, 0xFF,
];

// ---------------------------------------------------------------------------------------------------------------
// The earlier analysis's decoder, as its recorded output shows it

/// The Lead3's rows with the soft-dual heads `0x88`–`0x8F` unassigned, as the earlier decoder had them
/// (`L3-SD-FAMILY` decodes them).
fn d0_decode(b: &[u8]) -> Insn {
    match b.first() {
        Some(&h) if h & 0xF8 == 0x88 => Insn {
            len: 1,
            form: Form::Unknown(Unknown::Head(h)),
            word: decode_with(b, Rows::Rev2).word,
        },
        _ => decode(b),
    }
}

/// The earlier analysis's decoder (radare2 6.2.2 with its qualifier and `MDP` patches) as its recorded decode of 04.08
/// and 06.34 shows it \[R: out-of-process output, facts only\]: this crate's decoder but for five behaviours, each
/// measured site by site and switched by a parameter so the reconciliation can drop them one at a time:
///
/// - `B9`: the head `0xB9` (unassigned in SPRU374G) decodes as a two-byte form (here a stand-in without a
///   parallel-enable bit: it printed none there);
/// - `EB`: `MOV pair(HI(ACx)), dbl(Lmem)` (`0xEB`, code `xxSS1110`) does not decode;
/// - `GUESS`: the `MDP`-form moves (`0xDC`/`0xE5` codes `1101`/`1110`), which radare2 does not decode, take the earlier
///   analysis's own length: three bytes, two more for the operand modes `0110`/`0111`, one more for a following
///   `0x98`–`0x9A`;
/// - `K23`: a four-byte opcode's `*(#k23)` operand is read as a two-byte extension (a 6-byte instruction; SPRU374G
///   §3.2.2 and the code that follows make it 7), then one qualifier byte is taken if one follows;
/// - `QUAL`: at most one qualifier byte follows an instruction.
fn earlier_with<const B9: bool, const EB: bool, const GUESS: bool, const K23: bool, const QUAL: bool>(
    b: &[u8],
) -> Insn {
    if B9 && b.first() == Some(&0xB9) {
        let mut j = decode(&[0x20]);
        j.len = 2;
        return j;
    }
    let i = d0_decode(b);
    let (Form::Known(k), Some(row)) = (i.form, i.row()) else {
        return i;
    };
    if EB && row.bits == "11101011 MMMMMMMM xxss1110" {
        // the earlier stop at a row its decoder lacks: an unassigned sub-code of the head
        return Insn {
            len: 1,
            form: Form::Unknown(Unknown::Code(i.head())),
            word: i.word,
        };
    }
    let mut out = i;
    if K23 && k.ext_len == 3 && row.len == 4 {
        let mut n = usize::from(row.len) + 2;
        if matches!(b.get(n), Some(0x98 | 0x99 | 0x9A | 0x9C | 0x9D)) {
            n += 1;
        }
        out.len = n as u8;
    } else if QUAL && k.nquals > 1 {
        out.len -= k.nquals - 1;
    }
    if GUESS && matches!(row.cite, Cite::Delta("L3-MDP-LOAD" | "L3-MDP-STORE")) {
        let b1 = b.get(1).copied().unwrap_or(0);
        let mut n = 3usize;
        if b1 & 1 == 1 && matches!(b1 >> 1 & 0xF, 6 | 7) {
            n += 2;
        }
        if matches!(b.get(n), Some(0x98..=0x9A)) {
            n += 1;
        }
        out.len = n as u8;
    }
    out
}

/// The earlier analysis's decoder, all five behaviours.
fn earlier_decode(b: &[u8]) -> Insn {
    earlier_with::<true, true, true, true, true>(b)
}

/// The steps from the earlier analysis to the Lead3 descent, each undoing one more difference, in the order recorded at
/// the time.
fn steps() -> Vec<(&'static str, Options)> {
    let earlier = Rules::EARLIER;
    let cb = Rules {
        compare_branches: true,
        ..earlier
    };
    let rs = Rules {
        reset_stops: true,
        ..cb
    };
    let pp = Rules {
        pair_partner: true,
        ..rs
    };
    let o = |rules: Rules, decode: fn(&[u8]) -> Insn| Options { rules, decode };
    vec![
        ("earlier", o(earlier, earlier_decode)),
        ("compare-branch", o(cb, earlier_decode)),
        ("reset-stops", o(rs, earlier_decode)),
        ("b9-stop", o(rs, earlier_with::<false, true, true, true, true>)),
        ("eb-row", o(rs, earlier_with::<false, false, true, true, true>)),
        (
            "guessed-lengths",
            o(rs, earlier_with::<false, false, false, true, true>),
        ),
        ("k23-length", o(rs, earlier_with::<false, false, false, false, true>)),
        ("qualifiers", o(rs, d0_decode)),
        ("pair-partner", o(pp, d0_decode)),
        ("pair-base", o(Rules::LEAD3, d0_decode)),
        ("soft-dual", o(Rules::LEAD3, decode)),
    ]
}

// ---------------------------------------------------------------------------------------------------------------
// The measurements, as golden rows

fn reach_row(r: &Reach) -> String {
    let mut stops: BTreeMap<String, u32> = BTreeMap::new();
    for (_, u) in r.stops() {
        *stops.entry(stop_key(u)).or_default() += 1;
    }
    format!(
        "insns {} bytes {} covered {} stops {} [{}] overlaps {} shared {} into-pairs {} unmapped {}",
        r.instructions(),
        r.bytes(),
        r.covered().len(),
        r.stops().len(),
        stops
            .iter()
            .map(|(k, v)| format!("{k}:{v}"))
            .collect::<Vec<_>>()
            .join(" "),
        r.overlaps().len(),
        r.shared_starts().len(),
        r.into_pairs().len(),
        r.unmapped.len()
    )
}

fn reach_text(r: &Reach) -> String {
    r.sites.iter().fold(String::new(), |mut s, (a, x)| {
        let _ = writeln!(s, "{a:06X} {:06X} {}", x.flash, x.insn.len);
        s
    })
}

/// Every measurement of one die: `(key, value)` rows, from the image facts and the analysis's report `r`; `steps` are
/// the reconciliation's reaches (04.08 and 06.34).
fn measure(img: &[u8], d: &DspImage, r: &DspReport, steps: &[(&str, Reach)]) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut row = |k: &str, v: String| rows.push((k.to_owned(), v));
    let region = img
        .get(d.region.start as usize - 0x0100_0000..d.region.end as usize - 0x0100_0000)
        .unwrap();
    row(
        "region",
        format!(
            "{:08X}..{:08X} {} sha {}",
            d.region.start,
            d.region.end,
            d.region.len(),
            sha16(region)
        ),
    );
    let class = |c: VectorClass| format!("{c:?}").to_lowercase();
    row(
        "vectors",
        d.vectors
            .iter()
            .map(|v| format!("{}:{}:{:06X}", v.index, class(v.class), v.target))
            .collect::<Vec<_>>()
            .join(" "),
    );
    let b = &d.boot;
    row(
        "copy-table",
        format!(
            "word {:06X} flash {:08X} sections {} bytes {} padded {}",
            b.copy_table,
            flash_of_word(b.copy_table),
            b.sections.len(),
            b.copied_bytes(),
            b.sections.iter().filter(|s| s.padded).count()
        ),
    );
    row(
        "sections",
        b.sections
            .iter()
            .map(|s| {
                let pad = match (s.len & 1 == 1, s.pad) {
                    (false, _) => String::new(),
                    (true, Some(p)) => format!(" pad {p:02X}"),
                    (true, None) => " pad ?".to_owned(),
                };
                format!("{:06X}>{:06X}+{}{pad}", s.src, s.dst, s.len)
            })
            .collect::<Vec<_>>()
            .join(" "),
    );
    for (k, f) in b.fills.iter().enumerate() {
        row(
            &format!("fill{k}"),
            format!(
                "value {:04X} tables {:06X}/{:06X} ranges {}",
                f.value,
                f.tables.0,
                f.tables.1,
                f.ranges
                    .iter()
                    .map(|r| format!("{:X}-{:X}", r.start, r.end))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        );
    }
    match &b.cinit {
        Some(c) => row(
            "cinit",
            format!(
                "table {:06X} records {} words {} io {} sha {}",
                c.table,
                c.records.len(),
                c.records.iter().map(|r| u64::from(r.words)).sum::<u64>(),
                c.records.iter().filter(|r| r.io).count(),
                sha16(
                    c.records
                        .iter()
                        .map(|r| format!("{:06X}+{}{}\n", r.dst, r.words, if r.io { "io" } else { "" }))
                        .collect::<String>()
                )
            ),
        ),
        None => row("cinit", "none".to_owned()),
    }
    row(
        "boot",
        format!(
            "ivpd {:04X} ivph {:04X} ier-cleared {} init {:06X} main {:06X} terminal {:06X} assumptions {} port-writes {}",
            b.ivpd.unwrap_or(0),
            b.ivph.unwrap_or(0),
            b.ier_cleared,
            b.init.unwrap_or(0),
            b.main.unwrap_or(0),
            b.terminal,
            b.assumptions.len(),
            b.port_writes.len()
        ),
    );
    let reach = &r.reach;
    let code_bytes: Vec<u8> = reach
        .covered()
        .iter()
        .map(|a| img[(flash_of_program(*a) - DCT4_LINK_BASE) as usize])
        .collect();
    row(
        "reach",
        format!(
            "{} sha {} code-sha {}",
            reach_row(reach),
            sha16(reach_text(reach)),
            sha16(&code_bytes)
        ),
    );
    let blocks = &r.blocks;
    let n = |c: BlockClass| blocks.iter().filter(|b| b.class == c).count();
    row(
        "blocks",
        format!(
            "{} code {} data {} unclear {} sha {}",
            blocks.len(),
            n(BlockClass::Code),
            n(BlockClass::Data),
            n(BlockClass::Unclear),
            sha16(format!("{blocks:?}"))
        ),
    );
    for (key, c) in [("ports-reached", &r.reached), ("ports-linear", &r.linear)] {
        let (inside, outside) = c.joined();
        row(
            key,
            format!(
                "{} inside {} outside {} [{}] unresolved {}/{} sha {}",
                c.ports.len(),
                inside.len(),
                outside.len(),
                outside.iter().map(|p| format!("{p:04X}")).collect::<Vec<_>>().join(" "),
                c.unresolved.0,
                c.unresolved.1,
                sha16(format!("{:?}", c.ports))
            ),
        );
        if key == "ports-reached" {
            row(
                "mmrs",
                format!(
                    "{} 2C:{} 2D:{} 37:{} 5C:{} sha {}",
                    c.mmrs.len(),
                    c.mmrs.get(&0x2C).copied().unwrap_or(0),
                    c.mmrs.get(&0x2D).copied().unwrap_or(0),
                    c.mmrs.get(&0x37).copied().unwrap_or(0),
                    c.mmrs.get(&0x5C).copied().unwrap_or(0),
                    sha16(format!("{:?}", c.mmrs))
                ),
            );
        }
    }
    row(
        "isr-ctsi",
        r.isr_ctsi
            .iter()
            .map(|t| {
                format!(
                    "v{}:{}",
                    t.vector,
                    t.ports.keys().map(|p| format!("{p:04X}")).collect::<Vec<_>>().join(",")
                )
            })
            .collect::<Vec<_>>()
            .join(" "),
    );
    for (k, v) in status_rows(&r.status).into_iter().chain(mdi_rows(r)) {
        row(&k, v);
    }
    for (name, s) in steps {
        row(&format!("step-{name}"), reach_row(s));
    }
    rows
}

/// The status-register rows.
fn status_rows(st: &StatusCensus) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut row = |k: &str, v: String| rows.push((k.to_owned(), v));
    row(
        "status-bits",
        st.bits
            .iter()
            .map(|((r, b), u)| format!("ST{r}.{b}:+{}-{}", u.sets, u.clears))
            .collect::<Vec<_>>()
            .join(" "),
    );
    let intm = st.bits.get(&(1, 10)).cloned().unwrap_or_default();
    row(
        "intm",
        format!(
            "ST1.10 sets {} clears {} sets-then-exactly-4-nops {} ST1.11 {}",
            intm.sets,
            intm.clears,
            intm.set_nops.get(&4).copied().unwrap_or(0),
            st.bits.get(&(1, 11)).map_or(0, |u| u.sets + u.clears)
        ),
    );
    let per_mmr = |m: &BTreeMap<u8, BTreeMap<&'static str, u32>>| {
        m.iter()
            .map(|(a, t)| format!("{a:02X}:{}", t.values().sum::<u32>()))
            .collect::<Vec<_>>()
            .join(" ")
    };
    row(
        "status-mmrs",
        format!(
            "writes {} reads {} sha {}",
            per_mmr(&st.writes),
            per_mmr(&st.reads),
            sha16(format!("{:?} {:?} {:?}", st.writes, st.reads, st.masked))
        ),
    );
    rows
}

/// The MMR-use, MDI and first-needs rows.
fn mdi_rows(r: &DspReport) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    let mut row = |k: &str, v: String| rows.push((k.to_owned(), v));
    let rc = &r.reached;
    let uses: BTreeMap<u8, &BTreeMap<&'static str, u32>> = rc
        .mmr_uses
        .iter()
        .filter(|(a, _)| [0x2C, 0x2D, 0x37, 0x5C].contains(*a))
        .map(|(a, t)| (*a, t))
        .collect();
    row(
        "mmr-uses",
        format!(
            "{} sha {}",
            uses.iter()
                .map(|(a, t)| format!("{a:02X}:{}/{}", t.values().sum::<u32>(), t.len()))
                .collect::<Vec<_>>()
                .join(" "),
            sha16(format!("{uses:?}"))
        ),
    );
    // the MDI, and the roots that reach the first MDI traffic and RET write
    match &r.mdi {
        Some(MdiReport {
            mdi: m,
            calls: g,
            ret_writes,
        }) => {
            let n = |f: fn(&(BTreeSet<u32>, BTreeSet<u32>)) -> usize| {
                m.cursors.iter().map(|c| f(c).to_string()).collect::<Vec<_>>().join("/")
            };
            row(
                "mdi",
                format!(
                    "m2d {:06X} d2m {:06X} setups {} cursor-reads {} cursor-writes {}",
                    m.m2d,
                    m.d2m,
                    m.setups.len(),
                    n(|c| c.0.len()),
                    n(|c| c.1.len())
                ),
            );
            let ret: BTreeSet<u32> = ret_writes.iter().copied().collect();
            let roots = |sites: &BTreeSet<u32>| {
                let mut best: BTreeMap<Root, usize> = BTreeMap::new();
                for s in sites {
                    for (r, chain) in g.reached_from(*s) {
                        let e = best.entry(r).or_insert(usize::MAX);
                        *e = (*e).min(chain.len() - 1);
                    }
                }
                best.iter()
                    .map(|(r, d)| format!("{r}:{d}"))
                    .collect::<Vec<_>>()
                    .join(",")
            };
            row(
                "first-needs",
                format!(
                    "ret [{}] d2m-head [{}] m2d-tail [{}] m2d-head-read [{}]",
                    roots(&ret),
                    roots(&m.cursors[2].1),
                    roots(&m.cursors[1].1),
                    roots(&m.cursors[0].0)
                ),
            );
        }
        None => row("mdi", "none".to_owned()),
    }
    rows
}

// ---------------------------------------------------------------------------------------------------------------
// The builds' measured numbers

/// A build's measured numbers, where its row (`ngfxe_tests::builds::upp`) has them.
type Record = DspFacts;

fn record(build: &str) -> Record {
    ngfxe_tests::builds::upp::facts(build)
        .dsp_image
        .expect("a build with its record (builds())")
}

/// A port census's sets: the ports of the reached code, and those of the linear sweep.
type PortSets = (BTreeSet<u16>, BTreeSet<u16>);

/// The earlier census's reached and linear port sets for a build ([`EARLIER_PORTS`]); `None` for a build it did not
/// run on.
fn earlier_ports(build: &str) -> Result<Option<PortSets>, Failed> {
    let mut sets: BTreeMap<&str, BTreeSet<u16>> = BTreeMap::new();
    for f in golden::table(EARLIER_PORTS, "build") {
        let [b, set, ports] = f.as_slice() else {
            return Err(fail(format!(
                "dsp-image-earlier-ports.tsv: `{}` is not three columns",
                f.join("\t")
            )));
        };
        if *b != build {
            continue;
        }
        let ports = ports
            .split(' ')
            .map(|p| {
                u16::from_str_radix(p, 16)
                    .map_err(|e| fail(format!("dsp-image-earlier-ports.tsv: {build} {set}: {p}: {e}")))
            })
            .collect::<Result<BTreeSet<u16>, Failed>>()?;
        if sets.insert(set, ports).is_some() {
            return Err(fail(format!("dsp-image-earlier-ports.tsv: two {build} {set} rows")));
        }
    }
    match (sets.remove("reached"), sets.remove("linear")) {
        (Some(reached), Some(lin)) if sets.is_empty() => Ok(Some((reached, lin))),
        (None, None) if sets.is_empty() => Ok(None),
        _ => Err(fail(format!(
            "dsp-image-earlier-ports.tsv: {build} has not one reached and one linear row"
        ))),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The trials

/// The facts: the region, the vectors and the reset handler's tables.
fn check_facts(c: &mut Checks, d: &DspImage, rec: &Record) -> Result<(), Failed> {
    c.eq("region start", d.region.start, 0x0100_0104)?;
    c.eq("region end", d.region.end, rec.region_end)?;
    c.eq("records", d.vectors.len(), 32)?;
    c.eq("the table's end", d.vectors[31].at + 8, 0x0100_0206)?;
    c.eq("vector 0", d.vectors[0].target, rec.vector0)?;
    c.ok(
        "every vector classified from its code",
        d.vectors
            .iter()
            .all(|v| matches!(v.class, VectorClass::Reset | VectorClass::Live | VectorClass::Stub)),
    )?;
    let live: Vec<u8> = d
        .vectors
        .iter()
        .filter(|v| v.class == VectorClass::Live)
        .map(|v| v.index)
        .collect();
    c.eq(
        "the live vectors",
        live,
        vec![2, 3, 4, 6, 7, 9, 10, 12, 13, 14, 15, 24, 27],
    )?;
    c.eq("v25", d.vectors[25].class, VectorClass::Stub)?;
    c.eq("v26", d.vectors[26].class, VectorClass::Stub)?;
    c.eq("v27", d.vectors[27].class, VectorClass::Live)?;
    let b = &d.boot;
    if let Some((flash, n, bytes)) = rec.copy {
        c.eq("copy table", flash_of_word(b.copy_table), flash)?;
        c.eq("sections", b.sections.len(), n)?;
        c.eq("copied bytes", b.copied_bytes(), bytes)?;
    }
    c.eq("IVPD", b.ivpd, Some(0x4201))?;
    c.eq("IVPH", b.ivph, Some(0x4201))?;
    c.ok("IER cleared", b.ier_cleared)?;
    if let Some(m) = rec.main {
        c.eq("main", b.main, Some(m))?;
    }
    if let Some(fills) = rec.fills {
        let zero: Vec<(u32, u32)> = b.fills[0].ranges.iter().map(|r| (r.start, r.end)).collect();
        let paint: Vec<(u32, u32)> = b.fills[1].ranges.iter().map(|r| (r.start, r.end)).collect();
        c.eq("zero-fill", zero, fills.iter().map(|r| (r.0, r.1)).collect())?;
        c.eq("paint", paint, fills.iter().map(|r| (r.1, r.2)).collect())?;
        c.eq("paint value", b.fills[1].value, 0x951B)?;
    }
    Ok(())
}

/// The Lead3 descent and its census: no overlap, the stops, the ports, the status bits, the MDI.
fn check_descent(c: &mut Checks, build: &str, r: &DspReport, rec: &Record) -> Result<(), Failed> {
    let reach = &r.reach;
    c.eq("branch targets inside another instruction", reach.overlaps(), vec![])?;
    c.eq("decodes sharing a byte", reach.shared_starts(), vec![])?;
    c.eq("targets on a pair's second half", reach.into_pairs(), vec![])?;
    for (at, u) in reach.stops() {
        let listed = matches!(u, Unknown::Listed(_, r) if matches!(ROWS[r as usize].cite, Cite::Delta(_)));
        c.ok(
            &format!("the stop at {at:06X} is at an unassigned head or a listed delta ({u:?})"),
            matches!(u, Unknown::Head(h) if UNASSIGNED.contains(&h)) || listed,
        )?;
    }
    if let Some((insns, _, _)) = rec.earlier {
        c.ok("at least the earlier analysis's reach", reach.instructions() >= insns)?;
    }
    // the census against the earlier one
    let rc = &r.reached;
    if let Some((reached, lin)) = earlier_ports(build)? {
        let mine: BTreeSet<u16> = rc.ports.keys().copied().collect();
        let missing: Vec<u16> = reached.difference(&mine).copied().collect();
        c.eq("the earlier census's reached ports all found", missing, vec![])?;
        let new: Vec<u16> = mine.difference(&reached).copied().collect();
        c.ok(
            "each new reached port is one the earlier census saw in the linear sweep",
            new.iter().all(|p| lin.contains(p)),
        )?;
    }
    for mmr in [0x2C, 0x2D, 0x37] {
        c.ok(&format!("MMR {mmr:02X} in the census"), rc.mmrs.contains_key(&mmr))?;
    }
    // the status registers: INTM is ST1_55 bit 10 on the Lead3
    let st = &r.status;
    c.ok(
        "ST1_55 bit 10 set and cleared",
        st.bits.get(&(1, 10)).is_some_and(|u| u.sets > 0 && u.clears > 0),
    )?;
    c.eq(
        "ST1_55 bit 11 (revision 2's INTM) never set or cleared",
        st.bits.get(&(1, 11)).cloned(),
        None,
    )?;
    // the MDI: two 250-word rings back to back; the DSP writes the m2d tail and the d2m head, never the others
    let m = r.mdi.as_ref().map(|x| &x.mdi);
    c.ok("the MDI's two rings found", m.is_some())?;
    if let Some(m) = m {
        let writes: Vec<bool> = m.cursors.iter().map(|x| !x.1.is_empty()).collect();
        c.eq(
            "the cursors the DSP writes (m2d head, m2d tail, d2m head, d2m tail)",
            writes,
            vec![false, true, true, false],
        )?;
    }
    Ok(())
}

/// The descent's reconciliation: the earlier analysis reproduced, its differences undone in turn, the end at the Lead3
/// descent.
fn check_reconcile(c: &mut Checks, rec: &Record, steps: &[(&str, Reach)], reach: &Reach) -> Result<(), Failed> {
    if let (Some((insns, bytes, stops)), Some((_, first))) = (rec.earlier, steps.first()) {
        c.eq("the earlier instructions", first.instructions(), insns)?;
        c.eq("the earlier bytes", first.bytes(), bytes)?;
        c.eq("the earlier stops", first.stops().len(), stops)?;
    }
    for (name, insns, stops) in rec.categories {
        let k = steps
            .iter()
            .position(|(n, _)| n == name)
            .ok_or_else(|| fail(format!("no step {name}")))?;
        let count = |r: &Reach| (r.instructions() as i64, r.stops().len() as i64);
        let (a, b) = (count(&steps[k - 1].1), count(&steps[k].1));
        c.eq(
            &format!("category {name}: instructions, stops"),
            (b.0 - a.0, b.1 - a.1),
            (*insns, *stops),
        )?;
    }
    if let Some(want) = rec.earlier_reading {
        let r = &steps
            .iter()
            .find(|(n, _)| *n == "b9-stop")
            .ok_or_else(|| fail("no b9-stop step"))?
            .1;
        c.eq(
            "the reading recorded at the time",
            (r.instructions(), r.stops().len()),
            want,
        )?;
    }
    if let Some((_, last)) = steps.last() {
        c.eq(
            "the reconciliation ends at the Lead3 descent",
            last.sites.len(),
            reach.sites.len(),
        )?;
    }
    Ok(())
}

fn image_trial(build: &'static str, name: String) -> Trial {
    trial::on_die(&name, build, false, move |c| {
        let img = read_image(build)?;
        let d = dsp_image(&img).map_err(|e| fail(format!("{build}: {e}")))?;
        let rec = record(build);
        check_facts(c, &d, &rec)?;
        // one report: the Lead3 descent, the coverage, the census and the MDI
        let r = report(&img, &d).ok_or_else(|| fail(format!("{build}: the DSP region does not open")))?;
        check_descent(c, build, &r, &rec)?;
        let steps: Vec<(&str, Reach)> = if rec.earlier.is_some() {
            let program = Program::of(Flash::of(&img).unwrap(), &d.boot);
            let seeds: Vec<u32> = d.vectors.iter().map(|v| v.target).collect();
            steps()
                .into_iter()
                .map(|(n, o)| (n, descend(&program, &seeds, &o)))
                .collect()
        } else {
            Vec::new()
        };
        check_reconcile(c, &rec, &steps, &r.reach)?;
        let rows = measure(&img, &d, &r, &steps);
        let want = golden::rows(GOLDEN, build, "");
        if golden::recording() {
            for (k, v) in &rows {
                golden::record_line(RECORD, &format!("{build}\t{k}\t{v}")).map_err(fail)?;
            }
            c.ok("recorded", true)?;
        } else {
            for (k, v) in &rows {
                c.eq(&format!("golden {k}"), Some(v), want.get(k))?;
            }
            c.eq("golden rows", want.len(), rows.len())?;
        }
        Ok(())
    })
}

/// The decode differential over the firmware on `build`'s die.
fn decode_over_firmware(build: &'static str, name: String) -> Trial {
    trial::on_die(&name, build, false, move |c| {
        let cfg = Config::new(PageModel::Lead3Mdp);
        let (mut core, mut reference) = (CoreUnderTest::new(), RefUnderTest::new());
        let img = read_image(build)?;
        let d = dsp_image(&img).map_err(|e| fail(format!("{build}: {e}")))?;
        let flash = Flash::of(&img).unwrap();
        let program = Program::of(flash, &d.boot);
        let seeds: Vec<u32> = d.vectors.iter().map(|v| v.target).collect();
        let (reach, _) = descend_with_tables(&program, &seeds, &Options::LEAD3, d.boot.cinit.as_ref());
        let sweep = linear(&flash);
        for (set, starts) in [
            (
                "reached",
                reach.sites.iter().map(|(a, s)| (*a, s.insn)).collect::<Vec<_>>(),
            ),
            ("swept", sweep),
        ] {
            let (mut n, mut decoded, mut packets, mut refused, mut differ) = (0u64, 0u64, 0u64, 0u64, 0u64);
            let mut first = Vec::new();
            for (a, insn) in starts {
                // a start whose bytes run past the region's end is the same bytes' truncation on both sides
                if matches!(insn.form, Form::Unknown(Unknown::Truncated(_))) {
                    continue;
                }
                let Some(code) = program.code(a) else { continue };
                let bytes = &code[..code.len().min(8)];
                let want = reference.decode(cfg.model, cfg.decode, bytes);
                let got = core.decode(cfg.model, cfg.decode, bytes);
                n += 1;
                match want {
                    RawDecode::Insn(_) => decoded += 1,
                    // a soft-dual packet, decoded whole (the delta register's L3-SD-FAMILY)
                    RawDecode::SoftDual { .. } => packets += 1,
                    _ => refused += 1,
                }
                if got != want {
                    differ += 1;
                    if first.len() < 5 {
                        first.push(format!("{a:06X}: {got:?} vs {want:?}"));
                    }
                }
            }
            say(&format!(
                "the decode differential over the firmware: {build} {set}: {n} starts, {decoded} decoded by the reference as an instruction \
                 and {packets} as a soft-dual packet, {refused} refused, {differ} where the decoders disagree"
            ));
            c.eq(
                &format!("{set}: starts where the decoders disagree (the first: {first:?})"),
                differ,
                0,
            )?;
            c.ok(&format!("{set}: more than 10,000 starts ({n})"), n > 10_000)?;
        }
        Ok(())
    })
}

/// The mailbox `build`'s MCU names in its image is the one its row records for its DSP program.
fn mailbox_trial(build: &'static str, name: String) -> Trial {
    trial::on_die(&name, build, false, move |c| {
        let row = ngfxe_tests::builds()
            .get(build)
            .and_then(|b| b.build.dsp_programs.first())
            .and_then(|p| p.mailbox.value())
            .ok_or_else(|| fail(format!("{build}: no mailbox in its row")))?;
        let want = Mailbox {
            m2d_slots: row.m2d_slots,
            d2m_slots: row.d2m_slots,
            cursors: row.cursors,
            frame_counter: row.frame_counter,
        };
        c.eq("the mailbox its MCU names", mailbox(&read_image(build)?), Some(want))
    })
}

fn main() {
    let mut trials: Vec<Trial> = builds()
        .into_iter()
        .map(|b| image_trial(b, format!("dsp_image {b}")))
        .collect();
    trials.extend(
        builds()
            .into_iter()
            .map(|b| decode_over_firmware(b, format!("decode over the firmware {b}"))),
    );
    let upp = ngfxe_tests::builds().trialled().family("upp").ids();
    trials.extend(
        upp.into_iter()
            .map(|b| mailbox_trial(b, format!("the mailbox its MCU names {b}"))),
    );
    trials.push(Trial::test("ports join to the block map", || {
        // the join's rule on a few of the earlier census's rows
        for (p, block, off) in [
            (0x0001u16, "RHEA", 2u32),
            (0x5801, "DSPMIF", 2),
            (0x805D, "CTSI", 0xBA),
            (0x84AD, "MFI", 0x5A),
        ] {
            if block_of(mcu_of_port(p)) != Some((block, off)) {
                return Err(fail(format!("port {p:04X} does not join to {block} +{off:#X}")));
            }
        }
        Ok(())
    }));
    trial::run_within_jobs(trials);
}
