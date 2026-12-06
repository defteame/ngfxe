// SPDX-License-Identifier: MPL-2.0

//! A BB5 flash file as the census records it: the container's own structure as an inventory (the tokens' platform
//! facts, the devices, the partitions by name and size, the OS images) and the kind its contents make it. The structure
//! is `ngfxe-fmt-phoenix`'s reading (`bb5::analyse`); nothing here parses.
//!
//! Left out by rule: a BB5 file carries certificates, key digests and hash tables; the reader verifies what it can for
//! the tools' integrity checks, and the census records none of it (no certificate count, no key hierarchy, no digest
//! but the SHA-256 of a whole file or of a plain code partition). A security partition
//! (`ngfxe_fw_census::record::bb5_security_partition`) is listed by its name alone, without its address, size or
//! content, and its view is never read.
//!
//! The kind, by content: a file that carries the cellular engine's software partition (`MCUSW…`, `…ISASW`) or an OS
//! core ROM is a core; else one that carries a ROFx is a variant; else a ROFS a file-system image; else a FAT a user
//! area; a little-endian PPM window a language pack; a CNT image content; a file whose blocks address a memory card a
//! mass-memory image; a file that writes nothing and erases an erase-only file; anything else a BB5 file of no other
//! kind.

use ngfxe_bytes::hex::HexUpper;
use ngfxe_fmt_phoenix::SpaceId;
use ngfxe_fmt_phoenix::bb5::{Bb5, Dev, Image, Stored};
use ngfxe_fw_census::probe::socnames;
use ngfxe_fw_census::record::{Bb5Device, Bb5Facts, Bb5Loose, Bb5Partition, ImageKind, bb5_security_partition};

use crate::phoenix::FlashFile;

/// The device byte of a memory card (`ngfxe_fw_kb::bb5::DEVICE_TYPES`).
const MMC: u8 = 4;

/// The record's word for what an image starts with; empty for what the reader does not name.
pub(super) fn holds(k: Image) -> &'static str {
    match k {
        Image::RomEka1 => "rom.eka1",
        Image::RomEka2 => "rom.eka2",
        Image::ExtRomEka2 => "ext-rom.eka2",
        Image::Rofs => "rofs",
        Image::Rofx => "rofx",
        Image::Fat => "fat",
        Image::PpmLe => "ppm",
        Image::CntLe => "cnt",
        Image::Deflate | Image::Other | Image::Empty => "",
    }
}

/// One line of the image builder's text: its lines trimmed and joined (`06.02.002 / Elf2flash 07.10.000 / APE`).
fn tool_line(t: &str) -> String {
    t.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" / ")
}

fn push_unique(v: &mut Vec<String>, x: String) {
    if !x.is_empty() && !v.contains(&x) {
        v.push(x);
    }
}

/// What a partition holds: the OS image or file system inside it, else what its data starts with.
fn partition_holds(os: Option<(u64, Image)>, image: Image, image_1000: Image) -> &'static str {
    match os {
        Some((_, k)) => holds(k),
        None => {
            let h = holds(image);
            if h.is_empty() { holds(image_1000) } else { h }
        }
    }
}

/// The inventory of the BB5 structure `b` of container `c`.
pub(super) fn facts(c: &FlashFile, b: &Bb5) -> Bb5Facts {
    let t = &b.tokens;
    let mut f = Bb5Facts {
        built: t.time,
        asic_ids: t
            .asic
            .iter()
            .filter(|e| e.iter().any(|x| *x != 0))
            .map(|e| HexUpper(e).to_string())
            .collect(),
        ape_type: t.ape_type.clone(),
        ape_algorithm: t.ape_algorithm.as_ref().map(|a| a.trim().to_owned()),
        ape_hw: t.ape_hw.iter().map(|e| HexUpper(e).to_string()).collect(),
        ..Bb5Facts::default()
    };
    for line in &t.tool {
        push_unique(&mut f.tools, tool_line(line));
    }
    // the devices the data blocks address
    let mut devs: Vec<Dev> = Vec::new();
    for ((ctype, _, dev), _, _) in &b.blocks {
        if *ctype == 0x54 && !devs.contains(dev) {
            devs.push(*dev);
        }
    }
    devs.sort();
    for dev in devs {
        let (mut blocks, mut data) = (0u32, 0u64);
        for ((ctype, _, d), n, bytes) in &b.blocks {
            if *ctype == 0x54 && *d == dev {
                blocks = blocks.saturating_add(u32::try_from(*n).unwrap_or(u32::MAX));
                data = data.saturating_add(*bytes);
            }
        }
        let space = c.model.spaces.get(SpaceId::Bb5Dev(dev.asic));
        f.devices.push(Bb5Device {
            asic: dev.asic_name().to_owned(),
            device: dev.device_name().to_owned(),
            index: dev.index,
            base: space.map_or(0, |v| v.base),
            len: space.map_or(0, |v| v.len),
            data,
            blocks,
        });
    }
    for e in &t.erase {
        for (first, last) in &e.areas {
            f.erase.push([
                u64::from(e.dev.asic),
                u64::from(e.dev.device),
                u64::from(*first),
                u64::from(*last),
            ]);
        }
    }
    if let Some(toc) = &b.toc {
        f.toc = Some([toc.address, toc.entries.len() as u64]);
        toc.dev.asic_name().clone_into(&mut f.toc_asic);
    }
    for q in &b.partitions {
        let asic = q.dev.asic_name().to_owned();
        if bb5_security_partition(&q.name) {
            f.partitions.push(Bb5Partition {
                name: q.name.clone(),
                asic,
                security: true,
                ..Bb5Partition::default()
            });
            continue;
        }
        f.partitions.push(Bb5Partition {
            name: q.name.clone(),
            asic,
            security: false,
            at: Some(q.address),
            size: q.size.map(u64::from),
            written: Some(q.written),
            stored: match q.stored {
                Stored::Deflated => "deflated".to_owned(),
                _ => String::new(),
            },
            inflated: q.view.as_ref().and_then(|v| v.inflated),
            holds: partition_holds(q.os, q.image, q.image_1000).to_owned(),
            toc_only: false,
        });
    }
    // what the table of contents lists and the file does not write
    if let Some(toc) = &b.toc {
        let asic = toc.dev.asic_name().to_owned();
        for e in &toc.entries {
            if f.partitions.iter().any(|p| p.name == e.name && p.asic == asic) {
                continue;
            }
            if bb5_security_partition(&e.name) {
                f.partitions.push(Bb5Partition {
                    name: e.name.clone(),
                    asic: asic.clone(),
                    security: true,
                    toc_only: true,
                    ..Bb5Partition::default()
                });
                continue;
            }
            f.partitions.push(Bb5Partition {
                name: e.name.clone(),
                asic: asic.clone(),
                // an entry's offset is a 32-bit word from the table: one below the table wraps
                at: Some(e.address & 0xFFFF_FFFF),
                size: Some(u64::from(e.size)),
                toc_only: true,
                ..Bb5Partition::default()
            });
        }
    }
    for l in &b.images {
        f.loose.push(Bb5Loose {
            asic: l.dev.asic_name().to_owned(),
            at: l.address,
            len: l.len,
            holds: holds(l.image).to_owned(),
        });
    }
    f.loader = b
        .loader
        .as_ref()
        .map(|e| (e.name.clone().unwrap_or_default(), e.data_len));
    f.algorithm = b
        .algorithm_file
        .as_ref()
        .map(|e| (e.name.clone().unwrap_or_default(), e.data_len));
    // the names the structure itself spells: a partition named for the ASIC, the application engine's algorithm
    let mut names: Vec<String> = Vec::new();
    for p in &f.partitions {
        for n in socnames::scan(p.name.as_bytes()) {
            push_unique(&mut names, n);
        }
    }
    for n in socnames::scan(f.ape_algorithm.as_deref().unwrap_or_default().as_bytes()) {
        push_unique(&mut names, n);
    }
    names.sort();
    f.soc_names = names;
    f
}

/// The kind the contents of `b` make its file.
pub(super) fn kind(b: &Bb5) -> ImageKind {
    let part_kinds: Vec<Image> = b
        .partitions
        .iter()
        .flat_map(|q| [q.os.map(|(_, k)| k), Some(q.image), Some(q.image_1000)])
        .flatten()
        .collect();
    let loose: Vec<Image> = b.images.iter().map(|l| l.image).collect();
    let first: Vec<Image> = b.first_image.iter().map(|(_, _, k)| *k).collect();
    let any = |k: Image| part_kinds.contains(&k) || loose.contains(&k) || first.contains(&k);
    let cellular = b
        .partitions
        .iter()
        .any(|q| (q.name.starts_with("MCUSW") || q.name.ends_with("ISASW")) && q.written > 0);
    let data: Vec<Dev> = b
        .blocks
        .iter()
        .filter(|((ctype, _, _), _, _)| *ctype == 0x54)
        .map(|((_, _, dev), _, _)| *dev)
        .collect();
    if cellular || any(Image::RomEka1) || any(Image::RomEka2) {
        ImageKind::Core
    } else if any(Image::Rofx) {
        ImageKind::Variant
    } else if any(Image::Rofs) || any(Image::ExtRomEka2) {
        ImageKind::Rofs
    } else if any(Image::Fat) {
        ImageKind::UserArea
    } else if first.contains(&Image::PpmLe) {
        ImageKind::Ppm
    } else if first.contains(&Image::CntLe) {
        ImageKind::Content
    } else if data.iter().any(|d| d.device == MMC) {
        ImageKind::MassMemory
    } else if data.is_empty() && !b.tokens.erase.is_empty() {
        ImageKind::EraseOnly
    } else {
        ImageKind::Bb5
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_fmt_phoenix::bb5::Image;

    use super::{holds, partition_holds, tool_line};

    #[test]
    fn an_image_kind_has_its_word_and_a_partition_takes_its_os_images() {
        assert_eq!(holds(Image::RomEka2), "rom.eka2");
        assert_eq!(holds(Image::Other), "");
        assert_eq!(
            partition_holds(Some((0x400, Image::Rofs)), Image::Other, Image::Other),
            "rofs"
        );
        assert_eq!(partition_holds(None, Image::Other, Image::Rofx), "rofx");
        assert_eq!(partition_holds(None, Image::Deflate, Image::Empty), "");
    }

    #[test]
    fn the_builders_text_is_one_line() {
        assert_eq!(
            tool_line("06.02.002\n    Tool 07.10.000\n    APE\n"),
            "06.02.002 / Tool 07.10.000 / APE"
        );
        assert_eq!(tool_line(""), "");
    }
}
