// SPDX-License-Identifier: MPL-2.0

//! The WD2 image platform's reading of a laid die, as the session's WD2 opener reads one (`ngfxe_emu_session::open::wd2`):
//! a file headed by a WD2 core's boot block (`ngfxe_fw_facade::wd2::rom_layout`), read as the boot slot of a registered
//! board as long as it (its NOR dies end to end in base order, `ngfxe_catalogue::media::flash_dies`), the first in the
//! catalogue's order whose ROM drive names an identity, else the first whose flash holds a ROM; the identity the
//! drive's `sw.txt` spells (`ngfxe_fw_facade::wd2::identity`); its entry the reset vector at flash 0, an ARM `B` as
//! every EKA1 ROM header's first word; linked at flash address 0. A die is as long as its board's slot, which can be
//! longer than its first NOR die ([`ImageMachine::die_bytes`]). A core's flash file or an installer is a build's input:
//! the factory lays it, and this reading leaves it to the DCT-4 one, as every other image. Built with the family alone
//! (the shell's `wd2`), so the modules without it compile as they did.

use ngfxe_bytes::{IoError, ReadAt};
use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_catalogue::media::FlashDie;
use ngfxe_desc::Board;
use ngfxe_fw_facade::wd2::{drive, identity, is_dump, rom_layout};
use ngfxe_fw_mcu::entry::decode_branch;
use ngfxe_fw_mcu::ident::{FwIdent, IdentError};

use super::{
    ImageMachine, ResolveError, card_letter, send_ways, sends_files, special_texts, sync_also, sync_quiet, sync_way,
    takes,
};

/// Where WD2's cores are linked: flash address 0, the start of the first NOR die.
const LINK_BASE: u32 = 0;

/// The fill of a byte no die holds: erased NOR.
const ERASED: u8 = 0xFF;

/// A die read as a board's boot slot: the flash as the CPU reads it, each NOR die's span of the die at its base.
struct Slot<'a> {
    die: &'a [u8],
    /// Each bank's base, its offset in the die and its size.
    banks: Vec<(u64, usize, usize)>,
    len: u64,
}

impl<'a> Slot<'a> {
    /// The die `die` laid from `banks` in base order; `None` where its length is not theirs together.
    fn over(die: &'a [u8], banks: &[FlashDie]) -> Option<Slot<'a>> {
        let mut at = 0usize;
        let mut out = Vec::with_capacity(banks.len());
        let mut len = 0u64;
        for b in banks {
            out.push((u64::from(b.base), at, b.bytes as usize));
            at = at.checked_add(b.bytes as usize)?;
            len = len.max(u64::from(b.base).saturating_add(u64::from(b.bytes)));
        }
        (at == die.len() && at > 0).then_some(Slot { die, banks: out, len })
    }
}

impl ReadAt for Slot<'_> {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&self, off: u64, buf: &mut [u8]) -> Result<usize, IoError> {
        if off >= self.len {
            return Ok(0);
        }
        let n = usize::try_from(self.len.saturating_sub(off)).map_or(buf.len(), |room| room.min(buf.len()));
        let Some(out) = buf.get_mut(..n) else {
            return Ok(0);
        };
        out.fill(ERASED);
        let end = off.saturating_add(n as u64);
        for &(base, at, size) in &self.banks {
            let (lo, hi) = (off.max(base), end.min(base.saturating_add(size as u64)));
            if lo >= hi {
                continue;
            }
            let from = at.saturating_add(lo.saturating_sub(base) as usize);
            let to = lo.saturating_sub(off) as usize;
            let k = hi.saturating_sub(lo) as usize;
            if let (Some(dst), Some(src)) = (
                out.get_mut(to..to.saturating_add(k)),
                self.die.get(from..from.saturating_add(k)),
            ) {
                dst.copy_from_slice(src);
            }
        }
        Ok(n)
    }
}

/// A board's NOR dies in base order, none where the descriptors give none.
fn banks(board: &Board) -> Vec<FlashDie> {
    let mut dies = ngfxe_catalogue::media::flash_dies(board).unwrap_or_default();
    dies.sort_by_key(|d| d.base);
    dies
}

/// What a die read on a board holds: its identity and its reset vector's word.
struct Read {
    ident: Result<FwIdent, IdentError>,
    word: u32,
}

/// The die `image` read as `board`'s boot slot; `None` where it is not that slot's length or its flash holds no WD2
/// core's ROM.
fn read(image: &[u8], board: &Board) -> Option<Read> {
    let slot = Slot::over(image, &banks(board))?;
    let drive = drive(&slot).ok()??;
    let mut vector = [0u8; 4];
    let word = slot
        .read_exact_at(u64::from(LINK_BASE), &mut vector)
        .map_or(0, |()| u32::from_le_bytes(vector));
    Some(Read {
        ident: identity(&drive),
        word,
    })
}

/// The machine the staged image `image` (named `name`) resolves to, when it is headed by a WD2 core's boot block or
/// carries the family's marks (`crate::intake::FAMILY_MARKS`); `None` for any other. A ROM dump is refused by name.
pub(super) fn image_machine(name: &str, image: &[u8]) -> Option<Result<ImageMachine, ResolveError>> {
    let len = image.len() as u64;
    if is_dump(image, len) {
        return Some(Err(ResolveError::Other(
            "is a ROM dump (the phone's ROM as it reads it while it runs), not its flash image: the flash image is \
             built from the phone's installer, on its model's page"
                .to_owned(),
        )));
    }
    if rom_layout(image, len).is_none() && crate::intake::family_of_head(image) != Some("wd2") {
        return None;
    }
    let mut first = None;
    for board in ngfxe_catalogue::CATALOGUE.boards() {
        let Some(r) = read(image, board) else { continue };
        if r.ident.is_ok() {
            return Some(resolved(name, r, image.len()));
        }
        first.get_or_insert(r);
    }
    Some(match first {
        Some(r) => resolved(name, r, image.len()),
        None => Err(ResolveError::Other(format!(
            "is {} bytes; a die is its board's boot slot, its NOR dies end to end in base order, and no registered \
             board's is as long",
            image.len()
        ))),
    })
}

/// The machine of a die read as `r`, `len` bytes long: the catalogue's board by its identity, its card, the link base
/// held to the board's NOR, as the session's opener resolves.
fn resolved(name: &str, r: Read, len: usize) -> Result<ImageMachine, ResolveError> {
    let identity = match &r.ident {
        Ok(id) => FirmwareIdentity {
            product: Some(&id.product),
            version: Some(&id.version),
            product_type: None,
            key: None,
        },
        Err(IdentError::TwoProducts { .. }) => return Err(ResolveError::TwoProducts),
        Err(_) => FirmwareIdentity::default(),
    };
    let res = ngfxe_catalogue::resolve(&identity, None).map_err(ResolveError::Catalogue)?;
    let card = ngfxe_catalogue::card::card(&res).map_err(ResolveError::Other)?;
    if card.flash_base != LINK_BASE {
        return Err(ResolveError::Other(format!(
            "{name} is linked for flash at 0x{LINK_BASE:08X}; silicon {} decodes it at 0x{:08X}",
            card.silicon_id, card.flash_base
        )));
    }
    let content = res.build.and_then(|b| b.content);
    Ok(ImageMachine {
        die_bytes: len as u64,
        card,
        ident: r.ident.ok(),
        config_id: res.machine_config_id(),
        config_hash: res.machine_config_hash(),
        entry: decode_branch(r.word, LINK_BASE.wrapping_add(8)),
        dsp: ngfxe_catalogue::support::dsp_offer(&ngfxe_catalogue::CATALOGUE, res.build, res.pairing, res.board),
        identified: res
            .board
            .connectors
            .iter()
            .flat_map(|c| c.options.iter())
            .filter(|a| {
                a.kind
                    .identity()
                    .is_some_and(|id| res.build.and_then(|b| b.accessory_ids).is_some_and(|t| t.holds(id)))
            })
            .map(|a| a.id)
            .collect(),
        browser_home: content.and_then(|c| c.browser_home.value()),
        send_ways: content.map(send_ways).unwrap_or_default(),
        sends: content.and_then(sends_files),
        takes: content.and_then(takes),
        sync_way: content.and_then(sync_way),
        sync_also: content.map(sync_also).unwrap_or_default(),
        sync_quiet: content.is_some_and(sync_quiet),
        sync_off: res.sync_off().map(|s| s.why),
        // the drive in its flash and its memory card, whatever a build's links take
        files: true,
        // every board of the family has the slot (each product's `MMC` in `ngfxe-products-wd2`)
        card_slot: true,
        card_drive: content.and_then(card_letter),
        card_menu: res.product.and_then(|p| p.abilities.card_menu.value()),
        card_apps_numbered: res.product.and_then(|p| p.abilities.card_apps_numbered.value()) == Some(true),
        broadcast_menu: res.product.and_then(|p| p.abilities.broadcast_menu.value()),
        cache_menu: res.product.and_then(|p| p.abilities.cache_menu.value()).flatten(),
        upload_menu: res.product.and_then(|p| p.abilities.upload_menu.value()),
        broadcast_topic_first: res.product.and_then(|p| p.abilities.broadcast_topic_first.value()) == Some(true),
        special_texts: res.product.and_then(special_texts),
        flash_texts: res.product.and_then(|p| p.abilities.flash_texts.value()) == Some(true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image without a WD2 core's boot block is not one of these: the DCT-4 reading takes it.
    #[test]
    fn only_an_image_headed_by_the_family_s_boot_block_is_read_here() {
        assert!(image_machine("x", &[0xFF_u8; 0x1000]).is_none());
        assert!(image_machine("x", &[0_u8; 0x1000]).is_none());
    }

    /// A ROM dump (a synthetic core's ROM, `ngfxe_testkit::synth::wd2`: its virtual space from `iRomBase`) is the
    /// family's, refused by name; cut short it is no dump, and no board's die.
    #[test]
    fn a_rom_dump_is_refused_by_name() {
        let rom = ngfxe_testkit::synth::wd2::core(0x7610).rom;
        match image_machine("x", &rom) {
            Some(Err(ResolveError::Other(why))) => assert!(why.starts_with("is a ROM dump"), "{why}"),
            other => panic!("{:?}", other.map(|r| r.map(|m| m.card.board_id))),
        }
        match image_machine("x", &rom[..rom.len() - 0x1000]) {
            Some(Err(ResolveError::Other(why))) => assert!(why.contains("its board's boot slot"), "{why}"),
            other => panic!("{:?}", other.map(|r| r.map(|m| m.card.board_id))),
        }
    }

    /// A synthetic core (`ngfxe_testkit::synth::wd2`) whose `sw.txt` names a product of the family, laid as the boot
    /// slot of its board (its ROM at the flash addresses its map gives, in the NOR dies at their offsets in the slot),
    /// for every board of the family: read as the session reads a die, the board's machine, a whole die as long as its
    /// slot, longer than its first NOR die; the same core cut short is no board's die, refused in words.
    #[test]
    fn a_die_laid_on_its_board_s_slot_is_its_machine() {
        use ngfxe_testkit::synth::wd2 as syn;
        let ours = |b: &Board| b.nodes.iter().any(|n| n.silicon.soc == ngfxe_desc::SocKind::Wd2);
        let mut read = 0;
        for product in ngfxe_catalogue::CATALOGUE.products() {
            for board in product.boards.iter().filter(|b| ours(b)) {
                read += 1;
                let build = product.builds.iter().find_map(|b| b.mcu_version());
                let version = format!(
                    "V {}",
                    ngfxe_catalogue::support::version_text(build.expect("a build of the product"))
                );
                let core = syn::core_named(0x7610, &[&version, "22-05-04", product.designator, "(c)NMP"]);
                let dies = banks(board);
                let len: usize = dies.iter().map(|d| d.bytes as usize).sum();
                let mut die = vec![ERASED; len];
                for (off, &byte) in core.rom.iter().enumerate() {
                    let flash = u64::from(syn::flash_of(off));
                    let mut at = 0usize;
                    for d in &dies {
                        let base = u64::from(d.base);
                        if (base..base + u64::from(d.bytes)).contains(&flash) {
                            die[at + (flash - base) as usize] = byte;
                        }
                        at += d.bytes as usize;
                    }
                }
                let m = image_machine("die.nor", &die)
                    .expect("a die of the family")
                    .expect("its machine");
                assert_eq!(m.card.board_id, board.id);
                assert_eq!(m.ident.as_ref().map(|i| i.product.as_str()), Some(product.designator));
                assert_eq!(m.die_bytes, len as u64, "{}", board.id);
                assert!(
                    m.die_bytes > u64::from(m.card.flash_bytes),
                    "{}: the slot spans more than the first NOR die",
                    board.id
                );
                assert_eq!(
                    m.entry,
                    decode_branch(u32::from_le_bytes([die[0], die[1], die[2], die[3]]), 8)
                );
                assert!(m.entry.is_some(), "the reset vector decodes");
                assert!(m.card_slot, "{}", board.id);
                assert!(m.files, "{}: its drive is read, whatever its links take", board.id);
                assert_eq!(m.card_menu, product.abilities.card_menu.value(), "{}", board.id);
                assert!(m.card_menu.is_some(), "{}: the way to its card's files", board.id);
                assert_eq!(
                    m.card_apps_numbered,
                    product.abilities.card_apps_numbered.value() == Some(true),
                    "{}",
                    board.id
                );
                assert_eq!(
                    m.broadcast_menu,
                    product.abilities.broadcast_menu.value(),
                    "{}",
                    board.id
                );
                assert_eq!(m.upload_menu, product.abilities.upload_menu.value(), "{}", board.id);
                assert!(m.upload_menu.is_some(), "{}: its gallery uploads pictures", board.id);
                let short = &die[..len - 0x1000];
                match image_machine("short.nor", short) {
                    Some(Err(ResolveError::Other(why))) => assert!(why.starts_with("is "), "{why}"),
                    other => panic!("{:?}", other.map(|r| r.map(|m| m.card.board_id))),
                }
            }
        }
        assert!(read >= 2, "each board of the family");
    }

    /// A slot reads each NOR die's span at its base, erased between them, and only a die as long as the banks together
    /// is one.
    #[test]
    fn a_slot_reads_each_die_at_its_base() {
        let die: Vec<u8> = (0..8_u8).collect();
        let banks = [
            FlashDie {
                node: "n",
                refdes: None,
                base: 0x10,
                bytes: 4,
            },
            FlashDie {
                node: "n",
                refdes: None,
                base: 0,
                bytes: 4,
            },
        ];
        assert!(Slot::over(&die[..7], &banks).is_none());
        let mut sorted = banks.to_vec();
        sorted.sort_by_key(|d| d.base);
        let slot = Slot::over(&die, &sorted).expect("as long as the banks");
        assert_eq!(slot.len(), 0x14);
        let mut all = [0u8; 0x14];
        slot.read_exact_at(0, &mut all).unwrap();
        assert_eq!(&all[..4], &[0, 1, 2, 3]);
        assert!(all[4..0x10].iter().all(|&b| b == ERASED));
        assert_eq!(&all[0x10..], &[4, 5, 6, 7]);
    }
}
