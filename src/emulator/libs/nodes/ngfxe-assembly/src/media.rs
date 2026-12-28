// SPDX-License-Identifier: MPL-2.0

//! A phone's media as a snapshot holds them, read without a machine: the NOR as the pieces that differ from the die the run
//! laid (`ngfxe_part_mem::nor::state::die_of`), a DiskOnChip as the blocks that differ from the one the phone was made
//! with (`ngfxe_part_mem::docg3::array::disk_of`), a medium behind an adapter whole (the `medium` section). A NOR of
//! several dies has a section for each, in the image's order (`nor.nor.0`, `nor.nor.1`), and is one medium.

use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_desc::media::slot;
use ngfxe_emu_bus::{MEDIUM_SECTION, MEDIUM_STATE_VERSION};
use ngfxe_emu_state::d4sn;
use ngfxe_part_mem::docg3::array;
use ngfxe_part_mem::mmc;
use ngfxe_part_mem::nand;
use ngfxe_part_mem::nor::state as nor;

/// The node whose format keeps the NOR's section under the part's name alone (`nor`, not `upp.nor`).
const FLAT: &str = "upp";

/// One of a phone's media.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Medium {
    /// Its slot, as a media set names it (`upp.nor`).
    pub slot: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The media `file` holds, the NOR first ([`flash`]); `laid` is the die its run started from. `beside` gives the phone's
/// file of a slot, by its name (`ape.nand`): asked for a DiskOnChip alone, whose blocks the snapshot has as what differs
/// from the chip the phone was made with, which every file of the phone's begins with (`ngfxe_card::disk`). It is given
/// back as such a file.
///
/// # Errors
/// In words: as [`flash`]; a DiskOnChip's file that is not there or another phone's; a section another version wrote or
/// cut short.
pub fn of(
    file: &d4sn::File<'_>,
    laid: &[u8],
    beside: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Result<Vec<Medium>, String> {
    let mut out: Vec<Medium> = Vec::new();
    for s in &file.sections {
        let (node, leaf) = place(s);
        let behind = leaf.strip_prefix(MEDIUM_SECTION.name).and_then(|l| l.strip_prefix('.'));
        if let Some(slot) = behind {
            let payload = its(file, s, MEDIUM_STATE_VERSION)?;
            let whole = payload.split_first_chunk::<8>();
            let whole = whole.filter(|(n, b)| u64::from_le_bytes(**n) == b.len() as u64);
            out.push(Medium {
                slot: format!("{node}.{slot}"),
                bytes: whole.ok_or_else(|| format!("its {} is cut short", s.name))?.1.to_vec(),
            });
        } else if leaf == array::SECTION.name {
            let payload = its(file, s, array::STATE_VERSION)?;
            let slot = format!("{node}.{}", slot::NAND);
            let made = beside(&slot).ok_or_else(|| format!("the phone's {slot} is not here"))?;
            let bytes = array::disk_of(payload, &made)?.to_file();
            out.push(Medium { slot, bytes });
        }
    }
    out.insert(0, flash(file, laid)?);
    Ok(out)
}

/// The NOR `file` holds, over `laid`, the die its run started from.
///
/// # Errors
/// In words: no NOR in it, `laid` another die than the run's, a section another version wrote or cut short.
pub fn flash(file: &d4sn::File<'_>, laid: &[u8]) -> Result<Medium, String> {
    let mut flash: Option<Medium> = None;
    for s in &file.sections {
        let (node, leaf) = place(s);
        if !is_nor(leaf) {
            continue;
        }
        let payload = its(file, s, nor::STATE_VERSION)?;
        let whole = flash.get_or_insert_with(|| Medium {
            slot: format!("{node}.{}", nor::SECTION.name),
            bytes: Vec::new(),
        });
        // the image's part this die was laid from: what the dies before it left
        let part = laid.get(whole.bytes.len()..).unwrap_or_default();
        whole.bytes.extend(nor::die_of(payload, part)?);
    }
    flash.ok_or_else(|| "there is no flash in it".to_string())
}

/// A section's node and its name on the node.
fn place(s: &d4sn::Section) -> (&str, &str) {
    s.name.split_once('.').unwrap_or((FLAT, s.name.as_str()))
}

/// The payload of `s`, a section of the version `version`.
fn its<'a>(file: &d4sn::File<'a>, s: &d4sn::Section, version: u32) -> Result<&'a [u8], String> {
    if s.version != version {
        return Err(format!("its {} is another ngfxe's (version {})", s.name, s.version));
    }
    Ok(file.payload(s))
}

/// What the DiskOnChip that the phone of `file` was made with is known by (`ngfxe_card::disk::Disk::made`); `None` for a
/// phone without one, and for a section of another version. The snapshot loads on a phone made with that chip alone.
#[must_use]
pub fn disk_made(file: &d4sn::File<'_>) -> Option<u64> {
    let its = |s: &&d4sn::Section| place(s).1 == array::SECTION.name && s.version == array::STATE_VERSION;
    array::made_in(file.payload(file.sections.iter().find(its)?))
}

/// A NAND behind an adapter that nothing was laid in, as its file, for the slot `slot` of a board whose first boot
/// formats it: what its node makes of one that is erased. `None` for any other slot (the NOR, a memory card). A
/// DiskOnChip is never laid so: its node starts from it (`ngfxe_desc::media::started_from`).
#[must_use]
pub fn erased(slot: &str) -> Option<Vec<u8>> {
    (slot == slot::NAND).then(|| vec![nand::ERASED; nand::ARRAY_BYTES])
}

/// Whether `leaf` is a NOR die's section: the part's name, alone or with the die's place behind it.
fn is_nor(leaf: &str) -> bool {
    let place = leaf.strip_prefix(nor::SECTION.name);
    place.is_some_and(|p| p.is_empty() || p.starts_with('.'))
}

/// The `mmc.medium` section of a snapshot taken with a memory card in.
fn card_section<'a>(file: &d4sn::File<'a>) -> Option<&'a [u8]> {
    let leaf = mmc::MEDIUM_SECTION;
    let its = |s: &&d4sn::Section| {
        let name = s.name.split_once('.').and_then(|(_, l)| l.split_once('.'));
        name == Some((leaf.name, leaf.sub)) && s.version == leaf.version
    };
    file.sections.iter().find(its).map(|s| file.payload(s))
}

/// The memory card the snapshot `file` was taken with, as its session laid it: its sectors and its digest; `None`: none was in.
#[must_use]
pub fn card_laid(file: &d4sn::File<'_>) -> Option<(u32, u64)> {
    mmc::laid_in(card_section(file)?)
}

/// The memory card as the snapshot `file` holds it, over `laid`, the card its session laid; `None`: none was in, or another.
#[must_use]
pub fn card(file: &d4sn::File<'_>, laid: &ngfxe_card::Image) -> Option<ngfxe_card::Image> {
    mmc::card_in(card_section(file)?, laid)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use ngfxe_emu_state::Registry;

    /// A snapshot of these sections.
    fn snap(sections: &[(&str, u32, Vec<u8>)]) -> Vec<u8> {
        let mut reg = Registry::new();
        for (name, version, _) in sections {
            reg.register(name, *version).expect("a section");
        }
        let payload = reg
            .save(&mut |i: usize, v: &mut dyn ngfxe_emu_state::Visitor| {
                v.bytes(&mut sections[i].2.clone());
            })
            .expect("saved");
        d4sn::write(&d4sn::SnapInfo::default(), &payload)
    }

    fn read(sections: &[(&str, u32, Vec<u8>)]) -> Result<Vec<Medium>, String> {
        let snap = snap(sections);
        let file = d4sn::File::parse(&snap, "a.snap").expect("a snapshot");
        of(&file, &[], &mut |_| None)
    }

    /// A phone's DiskOnChip is read over any file of the same phone's, and given back as one.
    #[test]
    fn a_disk_is_read_over_the_one_the_phone_was_made_with() {
        use ngfxe_card::disk::{BLOCK, Disk, FLOOR};
        let mut made = Disk::erased(FLOOR).expect("a chip");
        for (n, b) in [(3, 1), (9, 7)] {
            made.block_mut(n).expect("a block")[0] = b;
        }
        let made = made.as_made();
        let mut a = array::Array::new(1);
        a.lay(&made.to_file()).expect("laid");
        assert!(a.erase(9));
        assert!(a.program(5 * array::PAGES, &[0x0F; array::CELL]));
        let now = a.disk().clone();
        let section = ngfxe_emu_state::save(array::SECTION.name, &mut a).expect("saved");
        let snap = snap(&[("ape.docg3-array", 1, section)]);
        let file = d4sn::File::parse(&snap, "a.snap").expect("a snapshot");
        assert_eq!(disk_made(&file), Some(made.made()));
        // the same phone's file, as made, as it is now and as the chip's raw contents
        for laid in [made.to_file(), now.to_file(), made.raw()] {
            let read = array::disk_of(file.payload(&file.sections[0]), &laid).expect("the disk");
            assert!(read == now, "the disk as the snapshot has it");
        }
        assert_eq!(now.block(5).map(|b| (b.len(), b[0])), Some((BLOCK, 0x0F)));
        // no file, and another phone's
        let read = |disk: Option<Vec<u8>>| of(&file, &[], &mut |slot| disk.clone().filter(|_| slot == "ape.nand"));
        assert_eq!(read(None), Err("the phone's ape.nand is not here".into()));
        let other = Err("it was not taken on a phone made with this DiskOnChip".into());
        assert_eq!(read(Some(now.as_made().to_file())), other);
        assert_eq!(read(Some(made.to_file())), Err("there is no flash in it".into()));
    }

    #[test]
    fn a_medium_behind_an_adapter_is_whole_and_what_is_not_one_is_said() {
        let mut nand = 3u64.to_le_bytes().to_vec();
        nand.extend([1, 2, 3]);
        assert_eq!(read(&[("space", 1, vec![0; 9])]), Err("there is no flash in it".into()));
        assert_eq!(
            read(&[("tiku.medium.nand", 1, nand.clone())]),
            Err("there is no flash in it".into())
        );
        assert_eq!(
            read(&[("tiku.medium.nand", 1, nand[..10].to_vec())]),
            Err("its tiku.medium.nand is cut short".into())
        );
        assert_eq!(
            read(&[("nor", 9, vec![])]),
            Err("its nor is another ngfxe's (version 9)".into())
        );
        assert_eq!(read(&[("nor", 1, vec![])]), Err("the flash in it is cut short".into()));
        assert_eq!(
            read(&[("wd2.nor.nor.0", 1, vec![])]),
            Err("the flash in it is cut short".into())
        );
        assert_eq!(read(&[("wd2.north", 1, vec![])]), Err("there is no flash in it".into()));
    }
}
