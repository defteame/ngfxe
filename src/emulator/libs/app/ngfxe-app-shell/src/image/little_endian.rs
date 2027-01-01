// SPDX-License-Identifier: MPL-2.0

//! The little-endian image platform's reading (the TIKU family's images), as the session's opener reads them
//! (`ngfxe_emu_session::open`'s second platform): an image carrying the header's two marks (`header::marked`) with an
//! enciphered window and an entry inside it; its MCU span the bytes up to the window's end, less the erased bytes
//! before it; its identity block read over that span by `ngfxe-fw-mcu`'s rule for these images
//! (`ngfxe_fw_mcu::little_endian_identity`, which every build has, so one without the family still names such an image);
//! its entry the header's; linked at flash address 0. Every other image is read as DCT-4's ([`super::image_machine`]),
//! whose refusals this one keeps, in their order. Built with the family alone (the shell's `tiku`), so the modules
//! without it compile as they did.

use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_fw_mcu::ident::IdentError;
use ngfxe_fw_mcu::tiku::header;

use super::{
    ImageMachine, ResolveError, card_letter, send_ways, sends_files, special_texts, sync_also, sync_quiet, sync_way,
    takes,
};

/// Where these images are linked: flash address 0.
const LINK_BASE: u32 = 0;

/// The machine the staged image `image` (named `name`) resolves to, when it is a little-endian image; `None` for any
/// other.
pub(super) fn image_machine(name: &str, image: &[u8]) -> Option<Result<ImageMachine, ResolveError>> {
    if !header::marked(image) {
        return None;
    }
    let h = header::parse(image);
    let (Some(_), Some(entry)) = (h.window, h.entry) else {
        return None;
    };
    // the identity over the MCU span: up to the window's end, less the erased bytes before it
    let ident = ngfxe_fw_mcu::little_endian_identity(image)?;
    Some(resolved(name, ident, entry))
}

/// The machine of an image of identity `ident` and entry `entry`: the catalogue's board, its card, the link base held
/// to the board's NOR, as the DCT-4 reading resolves.
fn resolved(
    name: &str,
    ident: Result<ngfxe_fw_mcu::ident::FwIdent, IdentError>,
    entry: u32,
) -> Result<ImageMachine, ResolveError> {
    let identity = match &ident {
        Ok(id) => FirmwareIdentity {
            product: Some(&id.product),
            version: Some(&id.version),
            product_type: None,
            key: None,
        },
        Err(IdentError::TwoProducts { .. }) => return Err(ResolveError::TwoProducts),
        Err(_) => FirmwareIdentity::default(),
    };
    let r = ngfxe_catalogue::resolve(&identity, None).map_err(ResolveError::Catalogue)?;
    let card = ngfxe_catalogue::card::card(&r).map_err(ResolveError::Other)?;
    if card.flash_base != LINK_BASE {
        return Err(ResolveError::Other(format!(
            "{name} is linked for flash at 0x{LINK_BASE:08X}; silicon {} decodes it at 0x{:08X}",
            card.silicon_id, card.flash_base
        )));
    }
    let content = r.build.and_then(|b| b.content);
    Ok(ImageMachine {
        die_bytes: u64::from(card.flash_bytes),
        card,
        ident: ident.ok(),
        config_id: r.machine_config_id(),
        config_hash: r.machine_config_hash(),
        entry: Some(entry),
        dsp: ngfxe_catalogue::support::dsp_offer(&ngfxe_catalogue::CATALOGUE, r.build, r.pairing, r.board),
        identified: r
            .board
            .connectors
            .iter()
            .flat_map(|c| c.options.iter())
            .filter(|a| {
                a.kind
                    .identity()
                    .is_some_and(|id| r.build.and_then(|b| b.accessory_ids).is_some_and(|t| t.holds(id)))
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
        sync_off: r.sync_off().map(|s| s.why),
        files: content.is_some(),
        // every board of the family has the slot (`ngfxe-products-tiku`'s `rh12::MMC`)
        card_slot: true,
        card_drive: content.and_then(card_letter),
        card_menu: r.product.and_then(|p| p.abilities.card_menu.value()),
        card_apps_numbered: r.product.and_then(|p| p.abilities.card_apps_numbered.value()) == Some(true),
        broadcast_menu: r.product.and_then(|p| p.abilities.broadcast_menu.value()),
        cache_menu: r.product.and_then(|p| p.abilities.cache_menu.value()).flatten(),
        upload_menu: r.product.and_then(|p| p.abilities.upload_menu.value()),
        broadcast_topic_first: r.product.and_then(|p| p.abilities.broadcast_topic_first.value()) == Some(true),
        special_texts: r.product.and_then(special_texts),
        flash_texts: r.product.and_then(|p| p.abilities.flash_texts.value()) == Some(true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An image without the marks, or marked with no window or entry, is not one of these: the DCT-4 reading takes it.
    #[test]
    fn only_a_marked_image_with_a_window_and_an_entry_is_read_here() {
        let blank = vec![0xFF_u8; 0x1000];
        assert!(image_machine("x", &blank).is_none());
        let mut marked = vec![0_u8; 0x1000];
        // the header's two marks (`ngfxe_fw_core::tiku`'s MAGIC at `+0x100` and MARK at `+0x128`)
        marked[0x100..0x104].copy_from_slice(&[0x7E, 0xAD, 0x1B, 0xB6]);
        marked[0x128..0x12C].copy_from_slice(b"KaeP");
        assert!(header::marked(&marked));
        assert!(image_machine("x", &marked).is_none(), "no window, no entry");
    }
}
