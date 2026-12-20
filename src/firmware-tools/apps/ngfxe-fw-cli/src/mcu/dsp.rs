// SPDX-License-Identifier: MPL-2.0

//! `mcu dsp IMG [--census]`: the DSP image an MCU image or a die carries (`ngfxe-fw-mcu::dsp`) and, with `--census`,
//! the Lead3 descent, the coverage, the port, MMR and status-register census, the MDI's rings and cursors and the call
//! chains to the first RET write and MDI traffic (`ngfxe-fw-analyze::c55x`'s report). Public: addresses,
//! lengths, counts, classes, row templates and hashes, and of the values the code writes only the reset handler's
//! structural ones (`IVPD`/`IVPH`, the fill values, an odd section's pad byte) — never a firmware byte.

use std::collections::BTreeMap;

use ngfxe_digest::Hex;
use ngfxe_fw_analyze::c55x::calls::Link;
use ngfxe_fw_analyze::c55x::coverage::BlockClass;
use ngfxe_fw_analyze::c55x::{MdiReport, StatusCensus, report};
use ngfxe_fw_core::vocab::count;
use ngfxe_fw_facade::identify::hex32;
use ngfxe_fw_mcu::dsp::{DspError, DspImage, Place, VectorClass, dsp_image};
use ngfxe_fw_mcu::wd2::dsp::{self as wd2_dsp, Claim, Wd2Dsp};
use ngfxe_isa_c55x::decode::Unknown;
use serde_json::{Value, json};

use crate::{Ctx, exit};

fn h24(v: u32) -> String {
    format!("0x{v:06X}")
}

fn class_name(c: VectorClass) -> &'static str {
    match c {
        VectorClass::Reset => "reset",
        VectorClass::Live => "live",
        VectorClass::Stub => "stub",
        VectorClass::Unmapped => "unmapped",
        VectorClass::Undecoded => "undecoded",
    }
}

/// A short SHA-256 (16 hex digits).
fn sha(bytes: &[u8]) -> String {
    let d = ngfxe_digest::sha256(bytes);
    Hex(d.get(..8).unwrap_or_default()).to_string()
}

/// The facts as JSON, and their text lines, the flash read as `place` lays it.
fn facts(img: &[u8], d: &DspImage, place: &Place) -> (Value, Vec<String>) {
    let region_sha = img
        .get(d.region.start.wrapping_sub(place.link) as usize..d.region.end.wrapping_sub(place.link) as usize)
        .map(sha)
        .unwrap_or_default();
    let flash_of_word = |w: u32| place.flash_of_word(w).unwrap_or(0);
    let b = &d.boot;
    let mut lines = vec![format!(
        "region       {}..{}  {} B  sha256 {region_sha}",
        hex32(d.region.start),
        hex32(d.region.end),
        d.region.len()
    )];
    let mut classes: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    for v in &d.vectors {
        classes.entry(class_name(v.class)).or_default().push(v.index);
    }
    lines.push(format!(
        "vectors      {} records ({} B copied by the MCU): {}",
        d.vectors.len(),
        d.region.table_bytes,
        classes
            .iter()
            .map(|(k, v)| format!("{k} {}", v.len()))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    for v in &d.vectors {
        lines.push(format!("  v{:<2} {:9} {}", v.index, class_name(v.class), h24(v.target)));
    }
    lines.push(format!(
        "handler      {}: {} steps, ends at {} (B $)",
        h24(b.handler),
        b.steps,
        h24(b.terminal)
    ));
    lines.push(format!(
        "copy table   word {} (flash {}): {} sections, {} B, {} odd",
        h24(b.copy_table),
        hex32(flash_of_word(b.copy_table)),
        b.sections.len(),
        b.copied_bytes(),
        b.sections.iter().filter(|s| s.len & 1 == 1).count()
    ));
    for s in &b.sections {
        let pad = match (s.len & 1 == 1, s.pad) {
            (false, _) => String::new(),
            (true, Some(p)) => format!("  (odd: the last word's pad byte 0x{p:02X})"),
            (true, None) => "  (odd: pad not known)".to_owned(),
        };
        lines.push(format!("  {} -> {}  {:>7} B{pad}", h24(s.src), h24(s.dst), s.len));
    }
    for s in &b.overrun {
        lines.push(format!(
            "  {} -> {}  {:>7} B  (past the list's end: its zero is missing)",
            h24(s.src),
            h24(s.dst),
            s.len
        ));
    }
    if let Some(list) = b.own_list {
        lines.push(format!(
            "unpacked     by the DSP from the list at {}: {} sections, {} B",
            h24(list),
            b.unpacked.len(),
            b.unpacked.iter().map(|u| u.bytes.len()).sum::<usize>()
        ));
        for u in &b.unpacked {
            lines.push(format!("  -> {}  {:>7} B", h24(u.dst), u.bytes.len()));
        }
    }
    for f in &b.fills {
        let words: u64 = f.ranges.iter().map(|r| u64::from(r.words())).sum();
        lines.push(format!(
            "fill {:04X}    tables {}/{}: {} ranges, {} words",
            f.value,
            h24(f.tables.0),
            h24(f.tables.1),
            f.ranges.len(),
            words
        ));
        for r in &f.ranges {
            lines.push(format!("  {}..{}", h24(r.start), h24(r.end)));
        }
    }
    if let Some(c) = &b.cinit {
        lines.push(format!(
            "cinit        table {}: {} records, {} words, {} to I/O",
            h24(c.table),
            c.records.len(),
            c.records.iter().map(|r| u64::from(r.words)).sum::<u64>(),
            c.records.iter().filter(|r| r.io).count()
        ));
    }
    let opt16 = |v: Option<u16>| v.map_or_else(|| "?".to_owned(), |x| format!("0x{x:04X}"));
    lines.push(format!(
        "IVPD {}  IVPH {}  IER {}",
        opt16(b.ivpd),
        opt16(b.ivph),
        if b.ier_cleared { "cleared" } else { "not cleared" }
    ));
    lines.push(format!(
        "init {}  main {}",
        b.init.map_or_else(|| "?".to_owned(), h24),
        b.main.map_or_else(|| "?".to_owned(), h24)
    ));
    lines.push(format!(
        "assumed      {} (polls that end; calls not followed)  port writes {}",
        b.assumptions.len(),
        b.port_writes.len()
    ));
    let vectors: Vec<Value> = d
        .vectors
        .iter()
        .map(|v| json!({"index": v.index, "class": class_name(v.class), "target": h24(v.target)}))
        .collect();
    let sections: Vec<Value> = b
        .sections
        .iter()
        .map(|s| {
            json!({"src": h24(s.src), "dst": h24(s.dst), "len": s.len,
                   "pad": s.pad.map(|p| format!("0x{p:02X}"))})
        })
        .collect();
    let fills: Vec<Value> = b
        .fills
        .iter()
        .map(|f| {
            json!({"value": format!("0x{:04X}", f.value), "tables": [h24(f.tables.0), h24(f.tables.1)],
                   "ranges": f.ranges.iter().map(|r| [h24(r.start), h24(r.end)]).collect::<Vec<_>>()})
        })
        .collect();
    let cinit = b.cinit.as_ref().map(|c| {
        json!({"table": h24(c.table), "records": c.records.len(),
               "words": c.records.iter().map(|r| u64::from(r.words)).sum::<u64>(),
               "io": c.records.iter().filter(|r| r.io).count()})
    });
    let j = json!({
        "region": {"start": hex32(d.region.start), "end": hex32(d.region.end), "bytes": d.region.len(),
                   "sha256_16": region_sha},
        "vectors": vectors,
        "handler": h24(b.handler),
        "steps": b.steps,
        "terminal": h24(b.terminal),
        "copy_table": {"word": h24(b.copy_table), "flash": hex32(flash_of_word(b.copy_table)), "bytes": b.copied_bytes(),
                       "sections": sections},
        "fills": fills,
        "cinit": cinit,
        "ivpd": b.ivpd.map(|v| format!("0x{v:04X}")),
        "ivph": b.ivph.map(|v| format!("0x{v:04X}")),
        "ier_cleared": b.ier_cleared,
        "init": b.init.map(h24),
        "main": b.main.map(h24),
        "assumptions": b.assumptions.len(),
        "port_writes": b.port_writes.len(),
    });
    (j, lines)
}

fn stop_key(u: Unknown) -> String {
    match u {
        Unknown::Head(h) => format!("head {h:02X}"),
        Unknown::Code(h) => format!("code {h:02X}"),
        Unknown::StrayQualifier(h) => format!("stray {h:02X}"),
        Unknown::Truncated(h) => format!("truncated {h:02X}"),
        Unknown::Listed(h, _) => format!("listed {h:02X}"),
    }
}

/// The descent, coverage and census (`ngfxe-fw-analyze`'s report) as JSON and text.
fn analysis(img: &[u8], d: &DspImage) -> Option<(Value, Vec<String>)> {
    let r = report(img, d)?;
    let reach = &r.reach;
    let mut stops: BTreeMap<String, u32> = BTreeMap::new();
    for (_, u) in reach.stops() {
        *stops.entry(stop_key(u)).or_default() += 1;
    }
    let blocks = &r.blocks;
    let count = |c: BlockClass| blocks.iter().filter(|b| b.class == c).count();
    let (rc, lc) = (&r.reached, &r.linear);
    let (ri, ro) = rc.joined();
    let (li, lo) = lc.joined();
    let isr = &r.isr_ctsi;
    let mut lines = vec![
        format!(
            "reach        {} instructions, {} B (unique {}), {} stops, {} overlaps, {} shared, {} into pairs, {} unmapped",
            reach.instructions(),
            reach.bytes(),
            reach.covered().len(),
            reach.stops().len(),
            reach.overlaps().len(),
            reach.shared_starts().len(),
            reach.into_pairs().len(),
            reach.unmapped.len()
        ),
        format!(
            "stops        {}",
            stops
                .iter()
                .map(|(k, v)| format!("{k}: {v}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        format!(
            "blocks       {} of 1 KiB: code {}, data {}, unclear {}",
            blocks.len(),
            count(BlockClass::Code),
            count(BlockClass::Data),
            count(BlockClass::Unclear)
        ),
        format!(
            "ports        reached {} ({} in a declared block, {} outside; {}/{} unresolved r/w), linear {} ({} in, {} out)",
            rc.ports.len(),
            ri.len(),
            ro.len(),
            rc.unresolved.0,
            rc.unresolved.1,
            lc.ports.len(),
            li.len(),
            lo.len()
        ),
        format!(
            "mmrs         {} addresses (mmap), 0x2C: {}, 0x2D: {}, 0x37: {}, 0x5C: {}",
            rc.mmrs.len(),
            rc.mmrs.get(&0x2C).copied().unwrap_or(0),
            rc.mmrs.get(&0x2D).copied().unwrap_or(0),
            rc.mmrs.get(&0x37).copied().unwrap_or(0),
            rc.mmrs.get(&0x5C).copied().unwrap_or(0)
        ),
    ];
    for (mmr, uses) in rc
        .mmr_uses
        .iter()
        .filter(|(a, _)| [0x2C, 0x2D, 0x37, 0x5C].contains(*a))
    {
        lines.push(format!(
            "  mmr 0x{mmr:02X}  {}",
            uses.iter()
                .map(|(t, n)| format!("{t} ×{n}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for t in isr {
        lines.push(format!(
            "  v{:<2} CTSI {}",
            t.vector,
            t.ports.keys().map(|p| format!("{p:04X}")).collect::<Vec<_>>().join(" ")
        ));
    }
    let (status_json, status_text) = status(&r.status);
    lines.extend(status_text);
    let (needs, mdi_text) = mdi_chains(r.mdi.as_ref());
    lines.extend(mdi_text);
    let isr_json: Vec<Value> = isr
        .iter()
        .map(|t| json!({"vector": t.vector, "ports": t.ports.keys().map(|p| format!("0x{p:04X}")).collect::<Vec<_>>()}))
        .collect();
    let reach_sha = sha(reach
        .sites
        .iter()
        .map(|(a, s)| format!("{a:06X} {}\n", s.insn.len))
        .collect::<String>()
        .as_bytes());
    let j = json!({
        "reach": {"instructions": reach.instructions(), "bytes": reach.bytes(), "covered": reach.covered().len(),
                  "stops": stops, "overlaps": reach.overlaps().len(), "shared": reach.shared_starts().len(),
                  "into_pairs": reach.into_pairs().len(), "unmapped": reach.unmapped.len()},
        "blocks": {"count": blocks.len(), "code": count(BlockClass::Code), "data": count(BlockClass::Data),
                   "unclear": count(BlockClass::Unclear)},
        "ports": {"reached": rc.ports.len(), "reached_in_block": ri.len(), "linear": lc.ports.len(),
                  "linear_in_block": li.len(),
                  "reached_ports": rc.ports.keys().map(|p| format!("0x{p:04X}")).collect::<Vec<_>>()},
        "mmrs": rc.mmrs.iter().map(|(k, v)| (format!("0x{k:02X}"), *v)).collect::<BTreeMap<_, _>>(),
        "mmr_uses": rc.mmr_uses.iter().map(|(k, v)| (format!("0x{k:02X}"), v)).collect::<BTreeMap<_, _>>(),
        "status": status_json,
        "isr_ctsi": isr_json,
        "mdi": needs,
        "sha256_16": {"reach": reach_sha},
    });
    Some((j, lines))
}

/// The status-register census as JSON and text.
fn status(st: &StatusCensus) -> (Value, Vec<String>) {
    let mut lines = vec!["status       BSET/BCLR k4 (sets/clears; sets followed by n NOPs):".to_owned()];
    for ((reg, bit), u) in &st.bits {
        lines.push(format!(
            "  ST{reg}_55 bit {bit:>2}  {:>3}/{:<3} {}",
            u.sets,
            u.clears,
            u.set_nops
                .iter()
                .map(|(n, k)| format!("{n} NOPs ×{k}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for (label, map) in [("writes", &st.writes), ("reads", &st.reads)] {
        for (mmr, uses) in map {
            lines.push(format!(
                "  {label} mmap(@{mmr:02X}h)  {}",
                uses.iter()
                    .map(|(t, n)| format!("{t} ×{n}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
    }
    let bits: Vec<Value> = st
        .bits
        .iter()
        .map(|((reg, bit), u)| {
            json!({"register": format!("ST{reg}_55"), "bit": bit, "sets": u.sets, "clears": u.clears,
                   "sets_then_nops": u.set_nops.iter().map(|(n, k)| (n.to_string(), *k)).collect::<BTreeMap<_, _>>()})
        })
        .collect();
    let by_mmr = |m: &BTreeMap<u8, BTreeMap<&'static str, u32>>| -> BTreeMap<String, BTreeMap<String, u32>> {
        m.iter()
            .map(|(k, v)| {
                (
                    format!("0x{k:02X}"),
                    v.iter().map(|(t, n)| ((*t).to_owned(), *n)).collect(),
                )
            })
            .collect()
    };
    let j = json!({"bits": bits, "writes": by_mmr(&st.writes), "reads": by_mmr(&st.reads)});
    (j, lines)
}

/// The MDI's rings and cursors, and the call chains from the roots to the first RET write and MDI traffic.
fn mdi_chains(found: Option<&MdiReport>) -> (Value, Vec<String>) {
    let mut lines = Vec::new();
    let Some(MdiReport {
        mdi: m,
        calls: g,
        ret_writes,
    }) = found
    else {
        lines.push("mdi          not found".to_owned());
        return (json!(null), lines);
    };
    lines.push(format!(
        "mdi          m2d ring {} (250 words), d2m ring {} ({} words), cursors {}..{}",
        h24(m.m2d),
        h24(m.d2m),
        m.d2m_slots,
        h24(m.cursor_base()),
        h24(m.cursor_base().wrapping_add(3))
    ));
    let names = ["m2d head", "m2d tail", "d2m head", "d2m tail"];
    for (name, (r, w)) in names.iter().zip(&m.cursors) {
        lines.push(format!(
            "  {name:9} read at {}, written at {}",
            count(r.len(), "site"),
            w.len()
        ));
    }
    let chain_text = |c: &[Link]| {
        c.iter()
            .map(|l| {
                l.call
                    .map_or_else(|| h24(l.function), |at| format!("{}@{}", h24(l.function), h24(at)))
            })
            .collect::<Vec<_>>()
            .join(" > ")
    };
    let mut events = serde_json::Map::new();
    for (event, sites) in [
        ("ret write", ret_writes.clone()),
        ("d2m head write", m.cursors[2].1.iter().copied().collect()),
        ("m2d tail write", m.cursors[1].1.iter().copied().collect()),
        ("m2d head read", m.cursors[0].0.iter().copied().collect()),
    ] {
        let mut per_site = Vec::new();
        for site in sites {
            lines.push(format!("  {event} at {}:", h24(site)));
            let mut from = serde_json::Map::new();
            for (root, chain) in g.reached_from(site) {
                lines.push(format!("    from {root}: {}", chain_text(&chain)));
                from.insert(root.to_string(), json!(chain_text(&chain)));
            }
            per_site.push(json!({"site": h24(site), "from": from}));
        }
        events.insert(event.to_owned(), json!(per_site));
    }
    (
        json!({"m2d": h24(m.m2d), "d2m": h24(m.d2m), "d2m_slots": m.d2m_slots, "cursors": h24(m.cursor_base()),
               "events": events}),
        lines,
    )
}

/// A claim's name in the census.
fn claim_name(c: Claim) -> String {
    match c {
        Claim::Count => "count".to_owned(),
        Claim::Vectors => "vectors".to_owned(),
        Claim::BootBlock => "boot block".to_owned(),
        Claim::Section(k) => format!("section {k}"),
        Claim::Cinit => "cinit".to_owned(),
        Claim::Tables => "tables".to_owned(),
        Claim::Zeros => "zeros".to_owned(),
        Claim::Unclaimed => "unclaimed".to_owned(),
    }
}

/// A WD2 core's program: its head, the block the MCU copies, the facts as a DCT-4 image's through the DSP's window,
/// and the byte census.
fn wd2_facts(img: &[u8], w: &Wd2Dsp) -> (Value, Vec<String>) {
    let place = Place {
        link: 0,
        program: wd2_dsp::WINDOW_PROGRAM,
        data: wd2_dsp::WINDOW_DATA,
        copied: Some((w.block.2, w.block.0, w.block.1)),
        follow_copies: true,
    };
    let d = DspImage {
        region: ngfxe_fw_mcu::dsp::Region {
            start: wd2_dsp::HEAD,
            end: w.end,
            table_bytes: w.table_bytes,
            vectors_at: wd2_dsp::VECTORS_AT,
            late_list: None,
        },
        vectors: w.vectors.clone(),
        boot: w.boot.clone(),
    };
    let (mut j, rest) = facts(img, &d, &place);
    let mut lines = vec![
        format!(
            "head         flash {}: the vector table's {} B, then the boot block's count",
            hex32(wd2_dsp::HEAD),
            w.table_bytes
        ),
        format!(
            "boot block   flash {}: {} B, linked at {} (the MCU copies it)",
            hex32(w.block.0),
            w.block.1,
            h24(w.block.2)
        ),
        format!(
            "window       program {} and data {} are flash 0",
            h24(wd2_dsp::WINDOW_PROGRAM),
            h24(wd2_dsp::WINDOW_DATA)
        ),
    ];
    lines.extend(rest);
    let t = wd2_dsp::totals(&w.census);
    lines.push(format!(
        "census       {}..{}  {} B: counts {}, vectors {}, boot block {}, sections {}, cinit {}, tables {}, zeros {}, \
         unclaimed {}",
        hex32(wd2_dsp::HEAD),
        hex32(w.end),
        w.end - wd2_dsp::HEAD,
        t[0],
        t[1],
        t[2],
        t[3],
        t[4],
        t[5],
        t[6],
        t[7]
    ));
    let mut spans = Vec::new();
    for &(c, at, n) in &w.census {
        if c == Claim::Unclaimed {
            lines.push(format!("  unclaimed {}..{}  {n} B", hex32(at), hex32(at + n)));
        }
        spans.push(json!({"claim": claim_name(c), "flash": hex32(at), "bytes": n}));
    }
    if let Value::Object(m) = &mut j {
        m.insert(
            "wd2".to_owned(),
            json!({"head": hex32(wd2_dsp::HEAD), "block": {"flash": hex32(w.block.0), "bytes": w.block.1,
                   "link": h24(w.block.2)}, "end": hex32(w.end), "census": spans}),
        );
    }
    (j, lines)
}

/// `mcu dsp`.
pub(crate) fn dsp(cx: &mut Ctx<'_>, image: &str, with_census: bool) -> u8 {
    let b = match crate::io::read_input(cx, image) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let d = match dsp_image(&b) {
        Ok(d) => d,
        // no DCT-4 region: a WD2 core's program, read through its DSP's own window
        Err(e @ DspError::NoEntry) => {
            let w = match wd2_dsp::read(&b) {
                Ok(w) => w,
                Err(w) => {
                    return cx.fail(
                        exit::REJECTED,
                        &format!("{image}: no DSP image: {e}; as a WD2 core's: {w}"),
                    );
                }
            };
            if with_census {
                return cx.fail(
                    exit::REJECTED,
                    &format!("{image}: a WD2 core's DSP program: --census reads a DCT-4 image's alone"),
                );
            }
            let (j, lines) = wd2_facts(&b, &w);
            if cx.json {
                cx.doc(&json!({"schema": "ngfxe.fw.mcu-dsp-wd2/1", "image": image, "dsp": j}));
            } else {
                for l in lines {
                    cx.line(&l);
                }
            }
            return exit::OK;
        }
        Err(e) => return cx.fail(exit::REJECTED, &format!("{image}: no DSP image: {e}")),
    };
    let (mut j, mut lines) = facts(&b, &d, &Place::DCT4);
    if with_census {
        match analysis(&b, &d) {
            Some((aj, al)) => {
                if let Value::Object(m) = &mut j {
                    m.insert("analysis".to_owned(), aj);
                }
                lines.extend(al);
            }
            None => return cx.fail(exit::FAILURE, &format!("{image}: the DSP region does not open")),
        }
    }
    if cx.json {
        cx.doc(&json!({"schema": "ngfxe.fw.mcu-dsp/1", "image": image, "dsp": j}));
    } else {
        for l in lines {
            cx.line(&l);
        }
    }
    exit::OK
}
