// SPDX-License-Identifier: MPL-2.0

//! A phone's media as a snapshot holds them, read without a machine: the NOR as the pieces that differ from the die the run
//! laid (`ngfxe_part_mem::nor::state::die_of`), a medium behind an adapter whole (the `medium` section). A NOR of several
//! dies has a section for each, in the image's order (`nor.nor.0`, `nor.nor.1`), and is one medium.

use alloc::format;
use alloc::string::{String, ToString as _};
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_emu_bus::{MEDIUM_SECTION, MEDIUM_STATE_VERSION};
use ngfxe_emu_state::d4sn;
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

/// The media `file` holds, the NOR first; `laid` is the die its run started from.
///
/// # Errors
/// In words: no NOR in it, `laid` another die than the run's, a section another version wrote or cut short.
pub fn of(file: &d4sn::File<'_>, laid: &[u8]) -> Result<Vec<Medium>, String> {
    let mut out: Vec<Medium> = Vec::new();
    let mut flash: Option<Medium> = None;
    for s in &file.sections {
        let (node, leaf) = match s.name.split_once('.') {
            Some(x) => x,
            None => (FLAT, s.name.as_str()),
        };
        let behind = leaf.strip_prefix(MEDIUM_SECTION.name).and_then(|l| l.strip_prefix('.'));
        let (slot, version) = match behind {
            Some(slot) => (slot, MEDIUM_STATE_VERSION),
            None if is_nor(leaf) => (nor::SECTION.name, nor::STATE_VERSION),
            None => continue,
        };
        if s.version != version {
            return Err(format!("its {} is another ngfxe's (version {})", s.name, s.version));
        }
        let payload = file.payload(s);
        let slot = format!("{node}.{slot}");
        if behind.is_some() {
            let whole = payload.split_first_chunk::<8>();
            let whole = whole.filter(|(n, b)| u64::from_le_bytes(**n) == b.len() as u64);
            let bytes = whole.ok_or_else(|| format!("its {} is cut short", s.name))?.1.to_vec();
            out.push(Medium { slot, bytes });
        } else {
            let whole = flash.get_or_insert_with(|| Medium {
                slot,
                bytes: Vec::new(),
            });
            // the image's part this die was laid from: what the dies before it left
            let part = laid.get(whole.bytes.len()..).unwrap_or_default();
            whole.bytes.extend(nor::die_of(payload, part)?);
        }
    }
    out.insert(0, flash.ok_or_else(|| "there is no flash in it".to_string())?);
    Ok(out)
}

/// A medium of the slot `slot` that nothing was laid in, as its file: what its node makes of one that is erased. `None`
/// for a slot whose medium is never laid so (the NOR, a memory card).
#[must_use]
pub fn erased(slot: &str) -> Option<Vec<u8>> {
    (slot == ngfxe_desc::media::slot::NAND).then(|| vec![nand::ERASED; nand::ARRAY_BYTES])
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
        of(&d4sn::File::parse(&snap(sections), "a.snap").expect("a snapshot"), &[])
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
