// SPDX-License-Identifier: MPL-2.0

//! `mcu tiku-dsp IMG [--census]` and `mcu tiku-chip IMG`: what a decrypted TIKU image says about its two DSP programs
//! (`ngfxe-fw-mcu::tiku::dsp`: where each lies, what the MCU hands each DSP, what each DSP's loaders load, the A-DSP's
//! section table checked; with `--census`, `ngfxe-fw-analyze::c55x::tiku`: the descent over the view the loaders leave,
//! every program byte classed, every dense run placed) and about its chip (`ngfxe-fw-mcu::tiku::chip`: the draft of a
//! chip table — the register tool's blocks joined with the linker's region table, the interrupt banks and sources, the
//! hardware timers with their clocks, the early pad settings, the pin table, the power chip's slots, the flash parts).
//! Public: addresses, lengths, counts, classes and the values the software names as its chip's configuration — never a
//! firmware byte.

use std::collections::BTreeSet;

use ngfxe_fw_analyze::audio::StreamKind;
use ngfxe_fw_analyze::c55x::tiku::{ByteClass, ProgramReport, analyse};
use ngfxe_fw_mcu::regions;
use ngfxe_fw_mcu::tiku::chip::{self, ChipTables};
use ngfxe_fw_mcu::tiku::dsp::load::{End, Limits};
use ngfxe_fw_mcu::tiku::dsp::{self, Claim, Handover, Program, Walk, Window};
use ngfxe_fw_mcu::tiku::ueme::{Access, Form};
use serde_json::{Value, json};

use crate::{Ctx, exit};

fn h(v: u32) -> String {
    format!("0x{v:06X}")
}

fn h8(v: u32) -> String {
    format!("0x{v:08X}")
}

fn end_text(e: &End) -> String {
    match e {
        End::Halt(a) => format!("halt at {}", h(*a)),
        End::Return(a) => format!("return at {}", h(*a)),
        End::Limit(a) => format!("step limit at {}", h(*a)),
        End::Unmodelled(a) => format!("unmodelled at {}", h(*a)),
        End::Unknown(a) => format!("unknown value at {}", h(*a)),
        End::NoCode(a) => format!("no code at {}", h(*a)),
    }
}

/// The loads grouped by copy site: `(site, loads, bytes, first flash byte, end, paths min, io)`.
fn sites(walk: &Walk) -> Vec<(u32, usize, u64, u32, u32, u16, bool)> {
    let mut out: Vec<(u32, usize, u64, u32, u32, u16, bool)> = Vec::new();
    for l in &walk.loads {
        let Some(f) = l.flash() else { continue };
        let e = f.saturating_add(l.bytes());
        match out.iter_mut().find(|s| s.0 == l.site && s.6 == l.io) {
            Some(s) => {
                s.1 += 1;
                s.2 += u64::from(l.bytes());
                s.3 = s.3.min(f);
                s.4 = s.4.max(e);
                s.5 = s.5.min(l.paths);
            }
            None => out.push((l.site, 1, u64::from(l.bytes()), f, e, l.paths, l.io)),
        }
    }
    out.sort_by_key(|s| s.3);
    out
}

/// One program's facts as JSON, and their text lines.
fn program_facts(p: &Program, h_o: &Handover, walk: &Walk, window: &Window) -> (Value, Vec<String>) {
    let mut lines = vec![format!(
        "{} program  {}..{}  {} B  page {}  ({})",
        p.slot.name(),
        h8(p.start),
        h8(p.end),
        p.len(),
        p.page(),
        p.rule.id()
    )];
    lines.push(format!(
        "  hand-over   vector record at {} (first byte 0x{:02X}) -> {}; boot block {}..{} -> {}; reset {}",
        h8(h_o.vector_at),
        h_o.vector_first,
        h(dsp::VECTOR_PAGE),
        h8(h_o.boot_at),
        h8(h_o.boot_at + dsp::BOOT_BYTES),
        h(h_o.boot_dst),
        h(h_o.reset)
    ));
    lines.push(format!(
        "  loaders     {} paths, {} steps; {} loads, {} B out of the window",
        walk.paths,
        walk.steps,
        walk.loads.len(),
        walk.loaded_bytes()
    ));
    let site_rows = sites(walk);
    for (site, n, b, lo, hi, paths, io) in &site_rows {
        lines.push(format!(
            "    site {}  {n:>4} loads {b:>7} B  from {}..{}  on {paths}/{} paths{}",
            h(*site),
            h8(*lo),
            h8(*hi),
            walk.paths,
            if *io { "  (to I/O)" } else { "" }
        ));
    }
    for l in walk.loads.iter().filter(|l| l.words >= 64) {
        lines.push(format!(
            "      {} +{:>6} B -> {}  on {}/{} paths",
            h8(l.flash().unwrap_or(0)),
            l.bytes(),
            h(l.dst_program()),
            l.paths,
            walk.paths
        ));
    }
    let mut ends: Vec<String> = walk.ends.iter().map(end_text).collect();
    ends.sort();
    ends.dedup();
    lines.push(format!("  path ends   {}", ends.join("; ")));
    let sections = (p.slot == dsp::Slot::Adsp)
        .then(|| dsp::checked_sections(window, p, dsp::ADSP_SECTION_TABLE))
        .flatten();
    let mut jsec = Value::Null;
    if let Some(t) = &sections {
        lines.push(format!(
            "  section table at {}: {} rows, {} verified against their XOR-16",
            h8(p.start + dsp::ADSP_SECTION_TABLE),
            t.len(),
            t.iter().filter(|s| s.verified).count()
        ));
        for s in t {
            lines.push(format!(
                "    {} -> {}  {:>6} B  flags 0x{:04X}  {}",
                h8(s.flash),
                h(s.dst),
                s.len,
                s.flags,
                if s.verified { "verified" } else { "XOR differs" }
            ));
        }
        jsec = json!(
            t.iter()
                .map(
                    |s| json!({"flash": s.flash, "dst": s.dst, "len": s.len, "flags": s.flags, "verified": s.verified})
                )
                .collect::<Vec<_>>()
        );
    }
    let map = dsp::map(p, h_o, walk);
    let unclaimed: Vec<&dsp::Run> = map.iter().filter(|r| r.claim == Claim::Unclaimed).collect();
    let total: u32 = unclaimed.iter().map(|r| r.len()).sum();
    lines.push(format!(
        "  unclaimed   {total} B of {} ({} runs of 256 B or more)",
        p.len(),
        unclaimed.iter().filter(|r| r.len() >= 0x100).count()
    ));
    for r in unclaimed.iter().filter(|r| r.len() >= 0x100) {
        lines.push(format!("    {}..{}  {:>6} B", h8(r.start), h8(r.end), r.len()));
    }
    let j = json!({
        "slot": p.slot.name(),
        "start": p.start,
        "end": p.end,
        "page": p.page(),
        "handover": {"vector_at": h_o.vector_at, "reset": h_o.reset, "boot_at": h_o.boot_at, "boot_dst": h_o.boot_dst},
        "walk": {
            "paths": walk.paths,
            "steps": walk.steps,
            "ends": ends,
            "sites": site_rows.iter().map(|(site, n, b, lo, hi, paths, io)| json!({
                "site": site, "loads": n, "bytes": b, "from": lo, "to": hi, "paths": paths, "io": io
            })).collect::<Vec<_>>(),
            "loads": walk.loads.iter().map(|l| json!({
                "site": l.site, "flash": l.flash(), "bytes": l.bytes(), "dst": l.dst_program(), "io": l.io, "paths": l.paths
            })).collect::<Vec<_>>(),
        },
        "sections": jsec,
        "unclaimed": unclaimed.iter().map(|r| json!([r.start, r.end])).collect::<Vec<_>>(),
    });
    (j, lines)
}

/// The analysis of one program as JSON, and its text lines.
fn census_facts(r: &ProgramReport) -> (Value, Vec<String>) {
    let mut lines = vec![format!(
        "  descent     {} seeds; {} instructions, {} B; stops {}",
        r.seeds.len(),
        r.reach.instructions(),
        r.reach.bytes(),
        r.stops()
            .iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    )];
    lines.push(format!(
        "  classes     {}",
        ByteClass::ALL
            .iter()
            .map(|c| format!("{} {}", c.name(), r.bytes(*c)))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    lines.push(format!(
        "  dense       {} of {} windows of 256 B ({:.1} %), {} runs",
        r.windows.1,
        r.windows.0,
        if r.windows.0 == 0 {
            0.0
        } else {
            100.0 * f64::from(r.windows.1) / f64::from(r.windows.0)
        },
        r.dense.len()
    ));
    for d in &r.dense {
        let uni = match d.uniform() {
            Some(true) => "uniform",
            Some(false) => "structured",
            None => "short",
        };
        lines.push(format!(
            "    {}..{} {:>4} windows  {:.3} bits/B  {uni:10}  {}  between {} and {}",
            h8(d.start),
            h8(d.end),
            d.windows,
            d.entropy,
            if d.untouched() {
                "untouched".to_owned()
            } else {
                format!("claimed {} reached {}", d.claimed, d.reached)
            },
            h8(d.after),
            h8(d.before)
        ));
    }
    for st in &r.streams {
        let kind = match st.kind {
            StreamKind::Mpeg { version, layer } => format!(
                "MPEG-{} layer {} audio, {} kbit/s",
                if version == 25 {
                    "2.5".to_owned()
                } else {
                    version.to_string()
                },
                ["I", "II", "III"]
                    .get(usize::from(layer).saturating_sub(1))
                    .unwrap_or(&"?"),
                st.kbps
            ),
            StreamKind::Adts => "AAC in ADTS".to_owned(),
        };
        lines.push(format!(
            "  stream      {}..{}  {kind}, {} frames at {} Hz",
            h8(st.start),
            h8(st.end),
            st.frames,
            st.rate
        ));
    }
    let j = json!({
        "streams": r.streams.iter().map(|st| json!({
            "kind": match st.kind { StreamKind::Mpeg { version, layer } => format!("mpeg{version}-l{layer}"), StreamKind::Adts => "adts".to_owned() },
            "start": st.start, "end": st.end, "frames": st.frames, "rate": st.rate, "kbps": st.kbps
        })).collect::<Vec<_>>(),
        "seeds": r.seeds.len(),
        "instructions": r.reach.instructions(),
        "stops": r.stops().iter().map(|(k, n)| json!([k, n])).collect::<Vec<_>>(),
        "classes": ByteClass::ALL.iter().map(|c| json!([c.name(), r.bytes(*c)])).collect::<Vec<_>>(),
        "windows": [r.windows.0, r.windows.1],
        "dense": r.dense.iter().map(|d| json!({
            "start": d.start, "end": d.end, "windows": d.windows, "claimed": d.claimed, "reached": d.reached,
            "after": d.after, "before": d.before, "entropy": d.entropy, "chi_max": d.chi_max, "uniform": d.uniform()
        })).collect::<Vec<_>>(),
    });
    (j, lines)
}

/// `mcu tiku-dsp IMG [--census]`.
pub(crate) fn tiku_dsp(cx: &mut Ctx<'_>, image: &str, with_census: bool) -> u8 {
    let b = match crate::io::read_input(cx, image) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let progs = dsp::programs(&b);
    if progs.is_empty() {
        return cx.fail(exit::REJECTED, &format!("{image}: no TIKU DSP program found"));
    }
    let window = Window::of(&b);
    let mut js = Vec::new();
    let mut lines = Vec::new();
    let mut code = exit::OK;
    for p in &progs {
        let ho = match dsp::handover(&window, p) {
            Ok(x) => x,
            Err(e) => {
                lines.push(format!("{} program at {}: {e}", p.slot.name(), h8(p.start)));
                js.push(json!({"slot": p.slot.name(), "start": p.start, "error": e.to_string()}));
                code = exit::PARTIAL;
                continue;
            }
        };
        let walk = match dsp::walk(&window, &ho, &Limits::DEFAULT) {
            Ok(w) => w,
            Err(e) => {
                lines.push(format!("{} program at {}: {e}", p.slot.name(), h8(p.start)));
                code = exit::PARTIAL;
                continue;
            }
        };
        let (mut j, l) = program_facts(p, &ho, &walk, &window);
        lines.extend(l);
        if with_census {
            let (aj, al) = census_facts(&analyse(&window, p, ho, walk));
            if let Value::Object(m) = &mut j {
                m.insert("analysis".to_owned(), aj);
            }
            lines.extend(al);
        }
        js.push(j);
    }
    if cx.json {
        cx.doc(&json!({"schema": "ngfxe.fw.mcu-tiku-dsp/1", "image": image, "programs": js}));
    } else {
        for l in lines {
            cx.line(&l);
        }
    }
    code
}

/// The chip-table draft's text: a reviewable list of the chip's blocks, banks, sources, timers, pads, pins, power-chip
/// slots and flash parts, in a format with no page in `docs/formats/` (a header line, then `[section]` blocks of
/// tab-separated rows).
fn draft_lines(t: &ChipTables, region_rows: &[u32]) -> Vec<String> {
    let mut out = vec!["# ngfxe.tiku.chip-draft/1".to_owned()];
    // blocks: the register tool's list joined with the region table's device rows
    let listed: BTreeSet<u32> = t.blocks.iter().flat_map(|b| b.blocks.iter().map(|x| x.base)).collect();
    let regions: BTreeSet<u32> = region_rows.iter().copied().collect();
    out.push(String::new());
    out.push(format!(
        "[blocks]\t{} in the block table{}, {} in the region table, {} in both",
        listed.len(),
        t.blocks
            .as_ref()
            .map(|b| format!(" at {}", h8(b.at)))
            .unwrap_or_default(),
        regions.len(),
        listed.intersection(&regions).count()
    ));
    out.push("base\textent\tkind\tlisted in".to_owned());
    let mut rows: Vec<(u32, Option<(u32, u32)>)> = t
        .blocks
        .iter()
        .flat_map(|b| b.blocks.iter().map(|x| (x.base, Some((x.extent, x.kind)))))
        .collect();
    for r in regions.difference(&listed) {
        rows.push((*r, None));
    }
    rows.sort_by_key(|r| r.0);
    for (base, ek) in rows {
        let both = match (listed.contains(&base), regions.contains(&base)) {
            (true, true) => "blocks, regions",
            (true, false) => "blocks",
            _ => "regions",
        };
        match ek {
            Some((e, k)) => out.push(format!("{}\t0x{e:04X}\t{k}\t{both}", h8(base))),
            None => out.push(format!("{}\t-\t-\t{both}", h8(base))),
        }
    }
    if let Some(i) = &t.interrupts {
        out.push(String::new());
        out.push(format!("[interrupt-banks]\t{} banks at {}", i.banks.len(), h8(i.at)));
        out.push("bank\tfirst\tsecond\tthird\tsources".to_owned());
        for (k, b) in i.banks.iter().enumerate() {
            let n = i.sources.iter().filter(|s| usize::from(s.bank) == k).count();
            out.push(format!(
                "{k}\t{}\t{}\t{}\t{n}",
                h8(b.pending),
                h8(b.mask_a),
                h8(b.mask_b)
            ));
        }
        out.push(String::new());
        out.push(format!(
            "[interrupt-sources]\t{} at {} ({} repeat an earlier one)",
            i.sources.len(),
            h8(i.sources_at),
            i.repeats()
        ));
        out.push("index\tbank\tbit".to_owned());
        for (k, s) in i.sources.iter().enumerate() {
            out.push(format!("{k}\t{}\t{}", s.bank, s.bit));
        }
    }
    if let Some(x) = &t.timers {
        out.push(String::new());
        out.push(format!("[timers]\t{} at {}", x.timers.len(), h8(x.at)));
        out.push("number\tbase\twidth\tclock".to_owned());
        for r in &x.timers {
            out.push(format!("{}\t{}\t{}\t{:.4}", r.number, h8(r.base), r.width(), r.clock()));
        }
    }
    if let Some(p) = &t.pads {
        out.push(String::new());
        out.push(format!("[pads]\t{} at {}", p.pads.len(), h8(p.at)));
        out.push("register\tvalue".to_owned());
        for r in &p.pads {
            out.push(format!("{}\t0x{:04X}", h8(r.register), r.value));
        }
    }
    out.extend(pin_lines(t));
    out.extend(slot_lines(t));
    out.extend(part_lines(t));
    out
}

/// The draft's `[pin-ports]` and `[pins]`: each port's register set, then each pin by number.
fn pin_lines(t: &ChipTables) -> Vec<String> {
    let Some(p) = &t.pins else {
        return Vec::new();
    };
    let mut out = vec![
        String::new(),
        format!("[pin-ports]\t{} ports", p.ports.len()),
        "port\tregisters".to_owned(),
    ];
    for (k, port) in p.ports.iter().enumerate() {
        let regs: Vec<String> = port.registers.iter().map(|r| h8(*r)).collect();
        out.push(format!("{k}\t{}", regs.join(" ")));
    }
    out.push(String::new());
    out.push(format!("[pins]\t{} at {}", p.pins.len(), h8(p.at)));
    out.push("pin\tport\tline\tbit\tflags".to_owned());
    for (k, x) in p.pins.iter().enumerate() {
        out.push(format!("{k}\t{}\t{}\t{}\t0x{:04X}", x.port, x.line, x.bit, x.flags));
    }
    out
}

/// An access as the draft names it.
const fn access_name(a: Access) -> &'static str {
    match a {
        Access::ReadOnly => "read-only",
        Access::Shadowed => "shadowed",
        Access::ReadWrite => "read-write",
        Access::WriteOnly => "write-only",
    }
}

/// The draft's `[ueme-slots]`: the power chip's slots with a register.
fn slot_lines(t: &ChipTables) -> Vec<String> {
    let Some(u) = &t.ueme else {
        return Vec::new();
    };
    let form = match u.form {
        Form::Packed => "packed",
        Form::Bytes => "bytes",
    };
    let mut out = vec![
        String::new(),
        format!(
            "[ueme-slots]\t{} of {} slots at {} ({form}); device 2 from slot 0x{:02X}",
            u.slots.len(),
            u.count,
            h8(u.at),
            u.split
        ),
        "slot\tdevice\taddress\tbits\taccess\tshadow".to_owned(),
    ];
    for x in &u.slots {
        let shadow = if x.access == Access::Shadowed {
            x.shadow.to_string()
        } else {
            "-".to_owned()
        };
        out.push(format!(
            "0x{:02X}\t{}\t{}\t{}\t{}\t{shadow}",
            x.slot,
            x.device,
            x.address,
            x.bits,
            access_name(x.access)
        ));
    }
    out
}

/// A PLL pair as `multiplier/divider`.
fn pair(p: [u8; 2]) -> String {
    let [m, d] = p;
    format!("{m}/{d}")
}

/// The draft's `[flash-parts]`: the NOR parts the start-up accepts.
fn part_lines(t: &ChipTables) -> Vec<String> {
    let Some(f) = &t.flash else {
        return Vec::new();
    };
    let mut out = vec![
        String::new(),
        format!(
            "[flash-parts]\t{} at {} ({}-byte rows)",
            f.parts.len(),
            h8(f.at),
            f.stride
        ),
        "maker:device\text\tflash word\tmcu pll\tdsp pll\tsti\tcommands".to_owned(),
    ];
    for x in &f.parts {
        out.push(format!(
            "{:04X}:{:04X}\t0x{:04X}\t{}\t{}\t{}\t{}\t{}",
            x.maker,
            x.device,
            x.ext,
            h8(x.flash_word),
            x.mcu_pll.map_or_else(|| "-".to_owned(), pair),
            pair(x.dsp_pll),
            x.sti & 0x3F,
            h8(x.commands)
        ));
    }
    out
}

/// `mcu tiku-chip IMG`.
pub(crate) fn tiku_chip(cx: &mut Ctx<'_>, image: &str) -> u8 {
    let b = match crate::io::read_input(cx, image) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let t = chip::tables(&b);
    if t == ChipTables::default() {
        return cx.fail(exit::REJECTED, &format!("{image}: no TIKU chip table found"));
    }
    let region_rows = t
        .regions
        .as_ref()
        .map(|r| regions::device_rows(&r.empty, 0x0800_0000))
        .unwrap_or_default();
    if cx.json {
        let j = json!({
            "schema": "ngfxe.fw.mcu-tiku-chip/1",
            "image": image,
            "regions": region_rows,
            "blocks": t.blocks.as_ref().map(|x| json!({"at": x.at, "rows": x.blocks.iter().map(|r| json!([r.base, r.extent, r.kind])).collect::<Vec<_>>()})),
            "interrupts": t.interrupts.as_ref().map(|x| json!({
                "at": x.at,
                "banks": x.banks.iter().map(|b| json!([b.pending, b.mask_a, b.mask_b])).collect::<Vec<_>>(),
                "sources_at": x.sources_at,
                "sources": x.sources.iter().map(|s| json!([s.bank, s.bit])).collect::<Vec<_>>(),
            })),
            "timers": t.timers.as_ref().map(|x| json!({"at": x.at, "rows": x.timers.iter().map(|r| json!({
                "number": r.number, "base": r.base, "width": r.width(), "clock_milli": r.clock_milli()
            })).collect::<Vec<_>>()})),
            "pads": t.pads.as_ref().map(|x| json!({"at": x.at, "rows": x.pads.iter().map(|r| json!([r.register, r.value])).collect::<Vec<_>>()})),
            "pins": t.pins.as_ref().map(|x| json!({
                "at": x.at,
                "ports": x.ports.iter().map(|p| json!(p.registers)).collect::<Vec<_>>(),
                "rows": x.pins.iter().map(|p| json!([p.port, p.line, p.bit, p.flags])).collect::<Vec<_>>(),
            })),
            "ueme": t.ueme.as_ref().map(|x| json!({
                "at": x.at, "count": x.count, "split": x.split,
                "slots": x.slots.iter().map(|s| json!({
                    "slot": s.slot, "device": s.device, "address": s.address, "bits": s.bits,
                    "access": access_name(s.access), "shadow": s.shadow,
                })).collect::<Vec<_>>(),
            })),
            "flash": t.flash.as_ref().map(|x| json!({
                "at": x.at, "stride": x.stride,
                "parts": x.parts.iter().map(|p| json!({
                    "maker": p.maker, "device": p.device, "ext": p.ext, "flash_word": p.flash_word,
                    "mcu_pll": p.mcu_pll, "dsp_pll": p.dsp_pll, "sti": p.sti & 0x3F, "commands": p.commands,
                })).collect::<Vec<_>>(),
            })),
        });
        cx.doc(&j);
    } else {
        for l in draft_lines(&t, &region_rows) {
            cx.line(&l);
        }
    }
    exit::OK
}
